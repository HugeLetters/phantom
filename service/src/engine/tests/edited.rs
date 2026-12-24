//! A file edited in place since Phantom noted it, as its torrent is added back with the pieces librqbit
//! saved (rules 5 and 10, #910): only that file's pieces are checked again, before librqbit is given
//! them, so what it samples always hashes. An edit is other bytes: the torrent stops at Files don't
//! match, the edit untouched (rule 2). librqbit's reads are held throughout: a check in full, or its
//! sample, waits there, so what's listed is the re-check's alone.

use super::*;

/// The file at `path` edited in place: its second piece other bytes.
fn edit(path: &Path) {
    use std::os::unix::fs::FileExt;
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
    let paused = tokio::time::timeout(STATUS_WITHIN, engine.command(other, TorrentCommand::Pause)).await;
    assert!(matches!(paused, Ok(Ok(()))), "another torrent's Pause, while the edited file is read: {paused:?}");
    assert_eq!(find(&engine, other).await.status, Status::Done { reached: None }, "the list goes on");
    rechecks.0.hold(false);
    cancelled.await.unwrap();
    gate.hold(false);
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    still_stopped(engine, id, &path).await;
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
