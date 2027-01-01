//! A file edited in place since Phantom noted it, as its torrent is added back with the pieces librqbit
//! saved (rules 5 and 10, #910): only that file's pieces are checked again, before librqbit is given
//! them, so what it samples always hashes. An edit is other bytes: the torrent stops at Files don't
//! match, the edit untouched (rule 2). librqbit's reads are held throughout: a check in full, or its
//! sample, waits there, so what's listed is the re-check's alone.

use super::super::machine::librqbit::Lib;
use super::*;

/// The file at `path` edited in place: its second piece other bytes.
fn edit(path: &Path) {
    use crate::platform::fs::FileExt;
    std::fs::OpenOptions::new().write(true).open(path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
}

/// A Seeding torrent of three files, a.bin, b.bin and c.bin, its reads waiting at `gate` while held.
async fn seeding(dir: &Path, gate: &Arc<super::super::files::Gate>) -> (Engine, u64) {
    let engine = engine_gated(dir, gate).await;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    (engine, id)
}

/// Torrent `id`'s file named `name`, by index: librqbit orders them its own way.
async fn index_of(engine: &Engine, id: u64, name: &str) -> usize {
    engine.details(id).await.unwrap().files.iter().position(|f| f.path.file_name().is_some_and(|n| n == name)).unwrap()
}

/// How many times torrent `id` had a file's pieces checked again.
async fn rechecked(engine: &Engine, id: u64) -> u32 {
    engine.inspect(move |a| a.torrents[&id].rechecked).await
}

/// Torrent `id`, added back, stopped at Files don't match before librqbit read anything, by one re-check.
async fn stopped_before_librqbit_reads(engine: &Engine, id: u64) {
    until_actor(engine, "its file checked again", move |a| !matches!(a.torrents[&id].lib, Lib::Rechecking(_) | Lib::Opening(_))).await;
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "the edited file's pieces checked again, at once");
    assert_eq!(rechecked(engine, id).await, 1);
}

/// [`stopped_before_librqbit_reads`], then still so once librqbit's reads go on, the edit at `path`
/// untouched.
async fn stopped_at_the_edit(engine: Engine, gate: &super::super::files::Gate, id: u64, path: &Path) {
    stopped_before_librqbit_reads(&engine, id).await;
    gate.hold(false);
    still_stopped(engine, id, path).await;
}

/// Still at Files don't match once librqbit sampled what it was given, the edit at `path` untouched.
async fn still_stopped(engine: Engine, id: u64, path: &Path) {
    sampled(&engine, id).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "librqbit's sample changes nothing");
    assert_eq!(std::fs::read(path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
    engine.stop().await;
}

/// #910: a Check of a Seeding torrent with a file edited in place, cancelled. Before, the Cancel handed
/// librqbit every piece it had, and its sample read the edited one or not: Checking in full, or
/// Seeding with a piece that doesn't hash.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_check_checks_again_a_file_edited_in_place() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id) = seeding(dir.path(), &gate).await;
    let path = file(dir.path(), "a.bin");
    edit(&path);
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    stopped_at_the_edit(engine, &gate, id, &path).await;
}

/// A Seeding torrent as [`seeding`]'s, with another Seeding in a folder of its own, and the gate its files
/// edited in place wait at before they're checked again, held.
async fn seeding_beside_another(dir: &Path, gate: &Arc<super::super::files::Gate>) -> (Engine, u64, u64, Opens) {
    let (engine, id) = seeding(dir, gate).await;
    let other = add_to(&engine, complete_torrent_in(dir, "other", 7).await, false, &dir.join("other")).await.unwrap().id;
    wait_for(&engine, other, Status::Seeding).await;
    let rechecks = Opens(engine.inspect(|a| a.hooks.rechecks.clone()).await);
    rechecks.0.hold(true);
    (engine, id, other, rechecks)
}

/// Waits until a re-check of files edited in place is held at `rechecks`.
async fn checked_again_held(rechecks: &Opens) {
    assert!(eventually(10, || rechecks.0.waiting()).await, "no file edited in place was checked again");
}

/// #1407: while an edited file's pieces are checked again, as long as its bytes take to read, another
/// torrent's Pause is answered and the list shows it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_checked_again_holds_up_no_other_torrent() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id, other, rechecks) = seeding_beside_another(dir.path(), &gate).await;
    let path = file(dir.path(), "a.bin");
    edit(&path);
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    let cancelled = engine.sent(id, TorrentCommand::CancelCheck).await;
    checked_again_held(&rechecks).await;
    wait_for(&engine, id, Status::Checking).await;
    let paused = tokio::time::timeout(STATUS_WITHIN, engine.command(other, TorrentCommand::Pause)).await;
    assert!(matches!(paused, Ok(Ok(()))), "another torrent's Pause, while the edited file is read: {paused:?}");
    assert_eq!(find(&engine, other).await.status, Status::Done { reached: None }, "the list goes on");
    rechecks.0.hold(false);
    cancelled.await.unwrap();
    gate.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    still_stopped(engine, id, &path).await;
}

/// A Seeding torrent, `id`, whose a.bin was edited in place, being checked again after a Cancel check, held
/// once it's read, before it answers.
struct CheckedAgain {
    engine: Engine,
    id: u64,
    rechecks: Opens,
}

/// [`CheckedAgain`], a.bin edited by `edit`.
async fn checked_again(dir: &Path, gate: &Arc<super::super::files::Gate>, edit: impl Fn(&Path)) -> CheckedAgain {
    let (engine, id, _, rechecks) = seeding_beside_another(dir, gate).await;
    edit(&file(dir, "a.bin"));
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    checked_again_held(&rechecks).await;
    gate.hold(false);
    CheckedAgain { engine, id, rechecks }
}

/// The file at `path` written again with the bytes it has: edited in place, and still the torrent's.
fn written_again(path: &Path) {
    use crate::platform::fs::FileExt;
    let bytes = std::fs::read(path).unwrap();
    std::fs::OpenOptions::new().write(true).open(path).unwrap().write_all_at(&bytes, 0).unwrap();
}

/// What's kept of torrent `id`: the pieces librqbit saved, its notes, and whether librqbit has it.
async fn kept(engine: &Engine, id: u64) -> (Option<Vec<u8>>, String, bool) {
    engine
        .inspect(move |a| {
            let torrent = &a.torrents[&id];
            let saved = std::fs::read(super::super::bitv::path(&a.session_folder(), &torrent.record.info_hash)).ok();
            (saved, format!("{:?}", torrent.record.notes), torrent.lib.torrent().is_some())
        })
        .await
}

/// #1407: while a file is checked again its torrent is Checking, with what's read of it so far, and
/// nothing is had, noted or granted by what's read before the answer is in: librqbit doesn't have it.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_whose_file_is_checked_again_is_checking_and_nothing_is_kept_till_its_over() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks, .. } = checked_again(dir.path(), &gate, edit).await;
    polls(&engine, 1).await;
    let row = find(&engine, id).await;
    assert_eq!((row.status, row.content.unwrap().progress_bytes), (Status::Checking, Some(2 * PIECE as u64)), "a.bin read");
    assert!(matches!(row.actions.get(Action::CancelCheck), proto::Answer::Refused { .. }), "nothing to go back to");
    let before = kept(&engine, id).await;
    assert_eq!((&before.0, before.2), (&Some(vec![0b1111_1100]), false), "every piece, as saved, and librqbit without them");
    settled(&engine).await;
    assert_eq!(kept(&engine, id).await, before, "size checks and polls change nothing of it");
    rechecks.0.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    let after = kept(&engine, id).await;
    assert!(after.0 != before.0 && after.1 != before.1, "the edit's pieces and its note go");
    still_stopped(engine, id, &file(dir.path(), "a.bin")).await;
}

/// The torrent's own commands wait for its file to be checked again, then do as asked, on what it found:
/// a Delete, a Move and a Rename take only the torrent's own files, and the edit stays.
#[tokio::test(flavor = "multi_thread")]
async fn the_torrents_own_commands_wait_till_its_file_is_checked_again() {
    let commands = |dir: &Path| {
        let to = dir.join("elsewhere");
        std::fs::create_dir_all(&to).unwrap();
        [
            TorrentCommand::Pause,
            TorrentCommand::Remove,
            TorrentCommand::Delete,
            super::moving::move_to(&to),
            TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None },
        ]
    };
    side_by_side(5, 0..5, |n: usize| async move {
        let dir = temp();
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let CheckedAgain { engine, id, rechecks, .. } = checked_again(dir.path(), &gate, edit).await;
        let command = commands(dir.path())[n].clone();
        let mut done = Box::pin(engine.sent(id, command.clone()).await);
        polls(&engine, 1).await;
        assert!(unanswered(&mut done).await, "{command:?} waits for its torrent");
        let leaves = matches!(command, TorrentCommand::Remove | TorrentCommand::Delete);
        assert_eq!(engine.listing().await.iter().all(|t| t.id != id), leaves, "{command:?}: off the list at once, as ever");
        if command == TorrentCommand::Pause {
            let row = find(&engine, id).await;
            assert_eq!(row.status, Status::Checking);
            assert!(!matches!(row.actions.get(Action::Resume), proto::Answer::Refused { .. }), "shown paused at once: Resume is offered");
        }
        assert!(["a.bin", "b.bin", "c.bin"].iter().all(|f| file(dir.path(), f).exists()), "{command:?} touches nothing yet");
        rechecks.0.hold(false);
        done.await.unwrap();
        assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap()[PIECE..], [0xee; PIECE], "{command:?}: the person's edit stays");
        let went = match command {
            TorrentCommand::Delete => Some(dir.path().join("trash")),
            TorrentCommand::Move { .. } => Some(dir.path().join("elsewhere/pack")),
            TorrentCommand::Rename { .. } => Some(dir.path().join("downloads/renamed")),
            _ => None,
        };
        assert_eq!(file(dir.path(), "b.bin").exists(), went.is_none(), "{command:?}: the torrent's own goes, if it goes");
        assert!(went.is_none_or(|to| to.exists()));
        engine.stop().await;
    })
    .await;
}

/// The file edited again once it was read, before the answer is in: what was read isn't the file any
/// more, so it's read again, and the piece that no longer hashes is never had.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_again_as_its_checked_again_is_read_again() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks, .. } = checked_again(dir.path(), &gate, written_again).await;
    let path = file(dir.path(), "a.bin");
    edit(&path);
    rechecks.0.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    assert_eq!(rechecked(&engine, id).await, 1, "only what was read of the file as it is now is kept");
    still_stopped(engine, id, &path).await;
}

/// A file another app keeps writing: changed again each time it's read, it isn't read again for ever. After the
/// second read the torrent is checked in full, as any Check is, so the Remove that waited runs.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_keeps_changing_is_checked_in_full_and_a_remove_runs() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let path = file(dir.path(), "a.bin");
    // Each edit has a time of its own, whatever the file system's tick. None before the file was made: macOS
    // would move that back too, and it would be another file.
    let edit_at = |seconds| {
        edit(&path);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() + Duration::from_secs(seconds))
            .unwrap();
    };
    let CheckedAgain { engine, id, rechecks: first } = checked_again(dir.path(), &gate, |_| edit_at(0)).await;
    // The next read waits at a gate of its own, held.
    let next = || async {
        let next = Arc::new(super::super::files::Gate::default());
        next.hold(true);
        let gate = next.clone();
        engine.inspect(move |a| a.hooks.rechecks = gate).await;
        Opens(next)
    };
    let mut removed = Box::pin(engine.sent(id, TorrentCommand::Remove).await);
    let second = next().await;
    edit_at(1);
    first.0.hold(false);
    checked_again_held(&second).await;
    assert!(unanswered(&mut removed).await, "it waits while the file is read again");
    let third = next().await;
    gate.hold(true);
    edit_at(2);
    second.0.hold(false);
    let removed = tokio::time::timeout(Duration::from_secs(15), removed).await;
    assert!(matches!(removed, Ok(Ok(()))), "the Remove runs: {removed:?}");
    assert!(!third.0.waiting(), "not read a third time by a re-check");
    assert!(engine.listing().await.iter().all(|t| t.id != id));
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit stays");
    gate.hold(false);
    engine.stop().await;
}

/// Files that a person cuts short as Phantom reads them again, unasked, are shorter than what was had of them: they're the
/// person's (rule 2), and stay as they left them. Each read them as not downloaded yet, and downloaded over them (#1642).
async fn left_as_cut(engine: Engine, id: u64, paths: &[PathBuf]) {
    until(&engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Downloading | Status::Seeding)).await;
    settled(&engine).await;
    let status = find(&engine, id).await.status;
    let lens: Vec<usize> = paths.iter().map(|p| std::fs::read(p).unwrap().len()).collect();
    assert_eq!((status, lens), (Status::FilesDontMatch, vec![3; paths.len()]));
    engine.stop().await;
}

fn cut(path: &Path) {
    std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(3).unwrap();
}

/// As its edited pieces are checked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_as_it_is_checked_again_is_left_as_it_is() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks } = checked_again(dir.path(), &gate, edit).await;
    let path = file(dir.path(), "a.bin");
    cut(&path);
    rechecks.0.hold(false);
    gate.hold(false);
    left_as_cut(engine, id, &[path]).await;
}

/// The second time they are, as the file changed the first time too: the torrent is checked in full then.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_as_it_is_checked_a_second_time_is_left_as_it_is() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks: first } = checked_again(dir.path(), &gate, edit).await;
    let path = file(dir.path(), "a.bin");
    let second = Opens(Arc::new(super::super::files::Gate::default()));
    second.0.hold(true);
    let next = second.0.clone();
    engine.inspect(move |a| a.hooks.rechecks = next).await;
    let later = std::time::SystemTime::now() + Duration::from_secs(1);
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(later).unwrap();
    first.0.hold(false);
    checked_again_held(&second).await;
    cut(&path);
    second.0.hold(false);
    gate.hold(false);
    left_as_cut(engine, id, &[path]).await;
}

/// As librqbit samples the pieces it's given back, no file changed before that: it checks in full by itself then.
#[tokio::test(flavor = "multi_thread")]
async fn files_cut_as_librqbit_samples_their_pieces_are_left_as_they_are() {
    let dir = temp_taken_out();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id) = seeding(dir.path(), &gate).await;
    settled(&engine).await;
    let destination = dir.path().join("downloads");
    take_away(&destination);
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    gate.hold(true);
    bring_back(&destination);
    assert!(eventually(10, || gate.waiting()).await, "it samples them");
    // Whichever pieces it samples.
    let paths = ["a.bin", "b.bin", "c.bin"].map(|name| file(dir.path(), name));
    paths.iter().for_each(|path| cut(path));
    gate.hold(false);
    left_as_cut(engine, id, &paths).await;
}

/// A stop, or a crash, while a file is checked again waits for none of it and keeps none of it: the next
/// start finds the file edited, and checks the torrent (rule 10).
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_or_a_crash_as_a_file_is_checked_again_leaves_the_start_to_check_it() {
    side_by_side(2, [false, true], |crash| async move {
        let dir = temp();
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let CheckedAgain { engine: first, id, rechecks, .. } = checked_again(dir.path(), &gate, edit).await;
        let ending = async {
            match crash {
                true => first.kill().await,
                false => first.stop().await,
            }
        };
        tokio::time::timeout(STATUS_WITHIN, ending).await.expect("it doesn't wait for the file to be read");
        drop(first);
        assert!(rechecks.0.waiting(), "still under way");
        let engine = engine(dir.path()).await;
        rechecks.0.hold(false);
        until(&engine, id, |s| *s == Status::FilesDontMatch).await;
        still_stopped(engine, id, &file(dir.path(), "a.bin")).await;
    })
    .await;
}

/// Its destination goes while a file is checked again: it's out of reach at once, and back, the file is
/// checked again anew. The first answer, late, is dropped.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_for_a_torrent_that_left_and_came_back_is_dropped() {
    let dir = temp_taken_out();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks, .. } = checked_again(dir.path(), &gate, edit).await;
    let destination = dir.path().join("downloads");
    take_away(&destination);
    until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
    bring_back(&destination);
    until(&engine, id, |s| *s == Status::Checking).await;
    rechecks.0.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(rechecked(&engine, id).await, 1, "one answer of the two is kept");
    still_stopped(engine, id, &file(dir.path(), "a.bin")).await;
}

/// ⌘Z of a Remove adds the torrent back, its edited file checked again: it's answered, and another ⌘Z
/// brings another torrent back meanwhile. ⌘Z of a Move to Trash that waits for the torrent waits for it to
/// end (rule 9), then puts the file back; other torrents' commands go on.
#[tokio::test(flavor = "multi_thread")]
async fn undos_go_on_while_a_file_is_checked_again() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id, other, rechecks) = seeding_beside_another(dir.path(), &gate).await;
    engine.command(other, TorrentCommand::Remove).await.unwrap();
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let path = file(dir.path(), "a.bin");
    edit(&path);
    for _ in 0..2 {
        tokio::time::timeout(STATUS_WITHIN, engine.undo()).await.expect("answered as the file is read").unwrap();
    }
    assert_eq!(find(&engine, id).await.status, Status::Checking);
    wait_for(&engine, other, Status::Seeding).await;
    let c = index_of(&engine, id, "c.bin").await;
    let trashing = engine.sent(id, TorrentCommand::TrashFiles { files: vec![c] }).await;
    let mut undone = Box::pin(engine.undo_sent().await);
    let paused = tokio::time::timeout(STATUS_WITHIN, engine.command(other, TorrentCommand::Pause)).await;
    assert!(matches!(paused, Ok(Ok(()))), "another torrent's Pause meanwhile: {paused:?}");
    assert!(unanswered(&mut undone).await, "it waits for the Move to Trash");
    assert!(file(dir.path(), "c.bin").exists(), "which hasn't started");
    rechecks.0.hold(false);
    assert!(matches!(trashing.await, Err(Failure::Refused(proto::Refusal::Undone))), "its client hears it was undone");
    undone.await.unwrap();
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    settled(&engine).await;
    assert!(file(dir.path(), "c.bin").exists(), "put back");
    still_stopped(engine, id, &path).await;
}

/// Another file put at its path once it was read, before the answer is in: what was read isn't of that one, which is the
/// person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_as_its_checked_again_is_left_as_it_is() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks } = checked_again(dir.path(), &gate, written_again).await;
    let (path, theirs) = (file(dir.path(), "a.bin"), dir.path().join("theirs.bin"));
    std::fs::write(&theirs, [0xee; 2 * PIECE]).unwrap();
    std::fs::rename(&theirs, &path).unwrap();
    rechecks.0.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    settled(&engine).await;
    assert_eq!(rechecked(&engine, id).await, 0, "nothing read of the one before is kept");
    assert_eq!(std::fs::read(&path).unwrap(), [0xee; 2 * PIECE], "the person's file");
    engine.stop().await;
}

/// Another file of the torrent, as noted till then, edited in place while a.bin is checked again, once a.bin is read: what's
/// read says nothing of it, so both are read before librqbit is given the pieces saved. It was Seeding with the edit's pieces
/// counted as had, unless librqbit's sample met one: its reads are held, so that's not what finds it here.
#[tokio::test(flavor = "multi_thread")]
async fn another_file_edited_as_one_is_checked_again_is_checked_too() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let CheckedAgain { engine, id, rechecks } = checked_again(dir.path(), &gate, written_again).await;
    let path = file(dir.path(), "b.bin");
    edit(&path);
    gate.hold(true);
    rechecks.0.hold(false);
    stopped_at_the_edit(engine, &gate, id, &path).await;
}

/// A file set Off deleted meanwhile (rule 6): librqbit isn't given its pieces.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_deleted_as_another_is_checked_again_has_its_pieces_dropped() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id, _, rechecks) = seeding_beside_another(dir.path(), &gate).await;
    let off = index_of(&engine, id, "c.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    written_again(&file(dir.path(), "a.bin"));
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    checked_again_held(&rechecks).await;
    std::fs::remove_file(file(dir.path(), "c.bin")).unwrap();
    rechecks.0.hold(false);
    until_actor(&engine, "given to librqbit", move |a| matches!(a.torrents[&id].lib, Lib::Resuming(_))).await;
    // Two pieces a file.
    assert_eq!(kept(&engine, id).await.0, Some(vec![0b1111_1100 & !(0b1100_0000 >> (2 * off))]));
    gate.hold(false);
    engine.stop().await;
}

/// Two torrents, each with a file edited in place, are checked again side by side.
#[tokio::test(flavor = "multi_thread")]
async fn two_torrents_have_their_files_checked_again_at_once() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id, other, rechecks) = seeding_beside_another(dir.path(), &gate).await;
    for id in [id, other] {
        engine.command(id, TorrentCommand::Remove).await.unwrap();
    }
    edit(&file(dir.path(), "a.bin"));
    written_again(&dir.path().join("other/pack/b.bin"));
    for _ in 0..2 {
        engine.undo().await.unwrap();
    }
    for id in [id, other] {
        wait_for(&engine, id, Status::Checking).await;
    }
    rechecks.0.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    wait_for(&engine, other, Status::Seeding).await;
    still_stopped(engine, id, &file(dir.path(), "a.bin")).await;
}

/// A Move of a torrent with a file edited in place: carried, only that file's pieces are checked again,
/// not every piece.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_checks_again_a_file_edited_in_place() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id) = seeding(dir.path(), &gate).await;
    edit(&file(dir.path(), "a.bin"));
    let to = dir.path().join("elsewhere");
    std::fs::create_dir_all(&to).unwrap();
    gate.hold(true);
    engine.command(id, super::moving::move_to(&to)).await.unwrap();
    until(&engine, id, |s| !matches!(s, Status::Moving { .. })).await;
    stopped_at_the_edit(engine, &gate, id, &to.join("pack/a.bin")).await;
}

/// A let-go (rule 6) of a torrent with another file edited in place: added back without the gone
/// file's pieces, the edited file's are checked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_let_go_checks_again_a_file_edited_in_place() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id) = seeding(dir.path(), &gate).await;
    let off = index_of(&engine, id, "c.bin").await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    let path = file(dir.path(), "a.bin");
    edit(&path);
    let added = engine.inspect(move |a| a.torrents[&id].added).await;
    gate.hold(true);
    std::fs::remove_file(file(dir.path(), "c.bin")).unwrap();
    until_actor(&engine, "added back without c.bin", move |a| {
        a.torrents.get(&id).is_some_and(|t| t.added > added && !t.record.phase.letting_go())
    })
    .await;
    stopped_at_the_edit(engine, &gate, id, &path).await;
}

/// ⌘Z of a Remove, a file edited in place meanwhile: added back with the pieces it had, but that
/// file's, which are checked again.
#[tokio::test(flavor = "multi_thread")]
async fn an_undone_remove_checks_again_a_file_edited_in_place() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let (engine, id) = seeding(dir.path(), &gate).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let path = file(dir.path(), "a.bin");
    edit(&path);
    gate.hold(true);
    let undoing = tokio::spawn(engine.undo_later());
    until_actor(&engine, "back in librqbit", move |a| a.torrents.get(&id).is_some_and(|t| t.lib.torrent().is_some())).await;
    stopped_before_librqbit_reads(&engine, id).await;
    gate.hold(false);
    undoing.await.unwrap().unwrap();
    still_stopped(engine, id, &path).await;
}

/// What has an unfinished file written into.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    Resume,
    Start,
    DriveBack,
    /// Set Normal from Off, the torrent running.
    Normal,
    UndoneRemove,
    Added,
    /// Another file, which the torrent stopped for, is set Off: it goes on without.
    OtherOff,
    /// The same, by ⌘Z of that file's Normal.
    OtherUndone,
    /// The same, sent to the Trash.
    OtherTrashed,
}

/// #1897: what somebody did on a network drive's server to a stopped torrent's file, which its client doesn't tell till it's asked
/// anew, is seen before anything is written into it, however that comes: an edit of a part not downloaded yet, and another name
/// given to the file. Nothing is written into either.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_network_drive_didnt_tell_yet_is_seen_before_a_file_is_written_into() {
    use super::checks::pack;
    const PIECE: usize = 16384;
    let all = [By::Resume, By::Start, By::DriveBack, By::Normal, By::UndoneRemove, By::Added];
    let others = [By::OtherOff, By::OtherUndone, By::OtherTrashed].map(|by| (true, by));
    let cases = [true, false].into_iter().flat_map(|linked| all.map(|by| (linked, by))).chain(others);
    side_by_side(6, cases, async |(linked, by)| {
        let dir = temp_taken_out();
        let (seeder, source, a, b) = pack(dir.path()).await;
        // Nobody gives the rest till it's edited.
        let seeding = seeder.with_torrents(|all| all.map(|(_, torrent)| torrent.clone()).next()).unwrap();
        seeding.wait_until_initialized().await.unwrap();
        seeder.pause(&seeding).await.unwrap();
        let path = file(dir.path(), "a.bin");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, [&a[..PIECE], &[0; 2 * PIECE]].concat()).unwrap();
        std::fs::write(file(dir.path(), "b.bin"), &b).unwrap();
        let mut engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let mut id = 0;
        if by != By::Added {
            id = add(&engine, &downloads, source.clone(), by == By::Resume).await.unwrap().id;
            wait_for(&engine, id, if by == By::Resume { Status::Paused } else { Status::Downloading }).await;
            settled(&engine).await;
        }
        let set = async |engine: &Engine, priority| {
            let files = vec![index_of(engine, id, "a.bin").await];
            engine.command(id, TorrentCommand::SetPriority { files, priority }).await
        };
        let other = async |engine: &Engine| vec![index_of(engine, id, "b.bin").await];
        match by {
            By::Resume | By::Added => {}
            By::Normal => {
                set(&engine, Priority::Off).await.unwrap();
                wait_for(&engine, id, Status::Seeding).await;
            }
            By::UndoneRemove => engine.command(id, TorrentCommand::Remove).await.unwrap(),
            By::OtherOff | By::OtherUndone | By::OtherTrashed => {
                if by == By::OtherUndone {
                    for priority in [Priority::Off, Priority::Normal] {
                        engine.command(id, TorrentCommand::SetPriority { files: other(&engine).await, priority }).await.unwrap();
                        settled(&engine).await;
                    }
                }
                std::fs::write(file(dir.path(), "b.bin"), [&b[..], b"more"].concat()).unwrap();
                wait_for(&engine, id, Status::FilesDontMatch).await;
                settled(&engine).await;
            }
            By::Start => engine.stop().await,
            By::DriveBack => {
                take_away(&downloads);
                until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
            }
        }
        let another = dir.path().join("kept.bin");
        let theirs = [&a[..PIECE], &[0xee; PIECE], &[0; PIECE]].concat();
        let (kept, edit) = (another.clone(), theirs.clone());
        crate::platform::on_server(&path, move |path| match linked {
            true if kept.exists() => Ok(()),
            true => std::fs::hard_link(path, &kept),
            false if std::fs::read(path)? == edit => Ok(()),
            false => std::fs::write(path, &edit),
        });
        let before = [&a[..PIECE], &[0; 2 * PIECE]].concat();
        seeder.unpause(&seeding).await.unwrap();
        match by {
            // Refused if it's seen by then that Replace is to be asked about.
            By::Resume => drop(engine.command(id, TorrentCommand::Resume).await),
            By::Start => engine = super::engine(dir.path()).await,
            By::DriveBack => bring_back(&downloads),
            By::Normal => drop(set(&engine, Priority::Normal).await),
            By::UndoneRemove | By::OtherUndone => drop(engine.undo().await),
            By::OtherOff => {
                let files = other(&engine).await;
                engine.command(id, TorrentCommand::SetPriority { files, priority: Priority::Off }).await.unwrap();
            }
            By::OtherTrashed => {
                let files = other(&engine).await;
                engine.command(id, TorrentCommand::TrashFiles { files }).await.unwrap();
            }
            By::Added => id = add(&engine, &downloads, source, false).await.unwrap().id,
        }
        // It says Files don't match already, of the other.
        settled(&engine).await;
        // It seeds without a.bin till that's set Normal.
        let whole = async || engine.details(id).await.unwrap().files.iter().all(|f| f.progress_bytes == Some(f.size_bytes));
        for _ in 0..2000 {
            let status = find(&engine, id).await.status;
            if status == Status::FilesDontMatch || status == Status::Seeding && whole().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "linked {linked}, {by:?}");
        engine.stop().await;
        let now = std::fs::read(if linked { &another } else { &path }).unwrap();
        assert!(now == if linked { before } else { theirs }, "linked {linked}, {by:?}: written into");
    })
    .await;
}

/// #1897: a network drive that can't say what a file is now has nothing written into it, however that comes: its torrent is out of
/// reach, never at an Error, and goes on by itself once the drive can. A Resume is refused, and pressed again then.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_whose_drive_cant_say_what_it_is_isnt_written_into() {
    use super::checks::pack;
    use std::sync::atomic::{AtomicBool, Ordering};
    const PIECE: usize = 16384;
    side_by_side(5, [By::Resume, By::Start, By::DriveBack, By::Normal, By::Added], async |by| {
        let dir = temp_taken_out();
        let (seeder, source, a, b) = pack(dir.path()).await;
        let seeding = seeder.with_torrents(|all| all.map(|(_, torrent)| torrent.clone()).next()).unwrap();
        seeding.wait_until_initialized().await.unwrap();
        seeder.pause(&seeding).await.unwrap();
        let path = file(dir.path(), "a.bin");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let before = [&a[..PIECE], &[0; 2 * PIECE]].concat();
        std::fs::write(&path, &before).unwrap();
        std::fs::write(file(dir.path(), "b.bin"), &b).unwrap();
        let mut engine = engine(dir.path()).await;
        let downloads = dir.path().join("downloads");
        let mut id = 0;
        if by != By::Added {
            id = add(&engine, &downloads, source.clone(), by == By::Resume).await.unwrap().id;
            wait_for(&engine, id, if by == By::Resume { Status::Paused } else { Status::Downloading }).await;
            settled(&engine).await;
        }
        let set = async |engine: &Engine, priority| {
            let files = vec![index_of(engine, id, "a.bin").await];
            engine.command(id, TorrentCommand::SetPriority { files, priority }).await
        };
        match by {
            By::Normal => {
                set(&engine, Priority::Off).await.unwrap();
                wait_for(&engine, id, Status::Seeding).await;
            }
            By::Start => engine.stop().await,
            By::DriveBack => {
                take_away(&downloads);
                until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
            }
            _ => {}
        }
        let fails = Arc::new(AtomicBool::new(true));
        let failing = fails.clone();
        // As a file another computer lets nobody write.
        crate::platform::on_server(&path, move |_| match failing.load(Ordering::SeqCst) {
            true => Err(std::io::Error::from(std::io::ErrorKind::ResourceBusy)),
            false => Ok(()),
        });
        seeder.unpause(&seeding).await.unwrap();
        match by {
            By::Resume => assert!(engine.command(id, TorrentCommand::Resume).await.is_err()),
            By::Start => engine = super::engine(dir.path()).await,
            By::DriveBack => bring_back(&downloads),
            By::Normal => drop(set(&engine, Priority::Normal).await),
            _ => id = add(&engine, &downloads, source, false).await.unwrap().id,
        }
        settled(&engine).await;
        if by != By::Resume {
            until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. } | Status::Error { .. })).await;
        }
        let status = find(&engine, id).await.status;
        assert!(!matches!(status, Status::Error { .. }), "{by:?}: {status:?}");
        assert!(std::fs::read(&path).unwrap() == before, "{by:?}: written into");
        assert!(!librqbit_live(&engine, id).await, "{by:?}");
        fails.store(false, Ordering::SeqCst);
        if by == By::Resume {
            engine.command(id, TorrentCommand::Resume).await.unwrap();
        }
        until(&engine, id, |s| matches!(s, Status::Error { .. } | Status::Seeding)).await;
        for _ in 0..1000 {
            if std::fs::read(&path).unwrap() == a {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(std::fs::read(&path).unwrap() == a, "{by:?}: {:?}", find(&engine, id).await.status);
        engine.stop().await;
    })
    .await;
}

/// #1897: a network drive isn't asked anew of files nothing is to be written into: those of a torrent that seeds, and, of a stopped
/// one, as it's renamed, checked, moved on its drive or deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_network_drive_is_asked_only_of_files_that_are_written_into() {
    use super::checks::pack;
    use std::sync::atomic::{AtomicUsize, Ordering};
    const PIECE: usize = 16384;
    let dir = temp();
    let (_seeder, source, a, b) = pack(dir.path()).await;
    let asks = Arc::new(AtomicUsize::new(0));
    let counted = |path: &Path| {
        let asks = asks.clone();
        crate::platform::on_server(path, move |_| {
            asks.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
    };
    let path = file(dir.path(), "a.bin");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &a).unwrap();
    std::fs::write(file(dir.path(), "b.bin"), &b).unwrap();
    let first = engine(dir.path()).await;
    let id = add(&first, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&first, id, Status::Seeding).await;
    settled(&first).await;
    first.stop().await;
    counted(&path);
    let engine = engine(dir.path()).await;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(asks.load(Ordering::SeqCst), 0, "of a whole one");

    engine.command(id, TorrentCommand::Pause).await.unwrap();
    until(&engine, id, |s| matches!(s, Status::Done { .. })).await;
    std::fs::write(&path, [&a[..PIECE], &[0; 2 * PIECE]].concat()).unwrap();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Paused).await;
    counted(&dir.path().join("downloads/renamed/a.bin"));
    counted(&dir.path().join("elsewhere/renamed/a.bin"));
    engine.command(id, TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None }).await.unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    engine.command(id, super::moving::move_to(&elsewhere)).await.unwrap();
    super::moving::moved(&engine, id).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert_eq!(asks.load(Ordering::SeqCst), 0, "of one that stays stopped");
    engine.stop().await;
}
