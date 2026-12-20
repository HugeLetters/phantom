//! #1332: a clash answered per file, a choice for the rest and per-file choices that override it, on a
//! Move, a Rename and a Place. A file renamed on the way lands under its new name, which the record's
//! map keeps; a name given that's taken refuses it.

use std::collections::{BTreeMap, BTreeSet};

use proto::{Answered, Choice, Clash, FileName, FilePath};

use super::moving::{bytes_in, move_to, moved};
use super::renaming::rename;
use super::*;

fn name(n: &str) -> FileName {
    FileName::new(n).unwrap()
}

/// The torrent's own bytes of each of the complete pack's files, by name.
fn own(dir: &Path) -> BTreeMap<&'static str, Vec<u8>> {
    ["a.bin", "b.bin", "c.bin"].into_iter().map(|n| (n, std::fs::read(file(dir, n)).unwrap())).collect()
}

/// What's in the Trash, by bytes.
fn trashed(dir: &Path) -> BTreeSet<Vec<u8>> {
    bytes_in(&dir.join("trash")).into_values().collect()
}

/// The record's map of where each placed file is, by index.
async fn layout(engine: &Engine, id: u64) -> BTreeMap<usize, FilePath> {
    engine.inspect(move |a| a.torrents[&id].record.layout.clone()).await
}

/// The clash a command is refused with: what's at each clashing file's new path, by its index.
fn clash_of(refused: Result<(), Failure>) -> Vec<proto::Found> {
    let (_, TorrentRefusal::Clash { files }) = refusal(refused) else { panic!("a clash") };
    files
}

/// A Move answered Replace for the rest, Use existing for a.bin and a name for b.bin: a's there is
/// taken and its own copy trashed, b's there stays with the torrent's beside it under its new name (the
/// record's map says so, and it's listed there), c's there goes to the Trash. A name given that's another
/// of its files' new paths is refused, nothing moved.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_answered_per_file_does_for_each_file_what_its_choice_says() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let own = own(dir.path());
    let elsewhere = dir.path().join("elsewhere");
    let at = |n: &str| elsewhere.join("pack").join(n);
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    for n in ["a.bin", "b.bin", "c.bin"] {
        std::fs::write(at(n), format!("mine {n}")).unwrap();
    }
    let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let found = clash_of(engine.command(id, move_to(&elsewhere)).await);
    assert_eq!(found.iter().map(|f| f.index).collect::<BTreeSet<_>>(), (0..3).collect(), "each found at its file's new path");
    let to = AbsolutePath::new(&elsewhere).unwrap();
    let answer = |b_name: &str| Answered {
        rest: Clash::Replace,
        files: [(a, Choice::UseExisting), (b, Choice::Rename { name: name(b_name) })].into(),
        found: found.clone(),
    };

    let taken = engine.command(id, TorrentCommand::Move { to: to.clone(), clash: Some(answer("c.bin")), name: None }).await;
    assert_eq!(refusal(taken).1, TorrentRefusal::NameTaken { path: AbsolutePath::new(at("c.bin")).unwrap() });
    assert!(file(dir.path(), "b.bin").exists() && trashed(dir.path()).is_empty(), "nothing moved");

    engine.command(id, TorrentCommand::Move { to, clash: Some(answer("b mine.bin")), name: None }).await.unwrap();
    moved(&engine, id).await;
    until(&engine, id, |s| *s != Status::Checking).await;
    assert_eq!(std::fs::read(at("a.bin")).unwrap(), b"mine a.bin", "Use existing: theirs taken");
    assert_eq!(std::fs::read(at("b.bin")).unwrap(), b"mine b.bin", "Rename: theirs stays");
    assert_eq!(std::fs::read(at("b mine.bin")).unwrap(), own["b.bin"], "the torrent's beside it, under its new name");
    assert_eq!(std::fs::read(at("c.bin")).unwrap(), own["c.bin"], "Replace: the torrent's in its place");
    assert_eq!(trashed(dir.path()), [own["a.bin"].clone(), b"mine c.bin".to_vec()].into(), "its own a, and theirs c");
    assert_eq!(layout(&engine, id).await, [(b, FilePath::new("b mine.bin").unwrap())].into());
    assert_eq!(engine.details(id).await.unwrap().files[b].path, Path::new("b mine.bin"), "listed under its new name");
    assert!(!dir.path().join("downloads/pack").exists(), "nothing left in the old destination");
    engine.stop().await;
}

/// A Rename answered Rename for the rest: each clashing file goes beside what's there, numbered, and the
/// rest under the new name as asked; its undo renames the torrent back and puts each file back under
/// its own name, leaving the person's.
#[tokio::test(flavor = "multi_thread")]
async fn a_rename_answered_rename_numbers_each_clashing_file_and_its_undo_puts_them_back() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let own = own(dir.path());
    std::fs::create_dir_all(downloads.join("New")).unwrap();
    std::fs::write(downloads.join("New/a.bin"), b"mine").unwrap();
    std::fs::write(downloads.join("New/a (2).bin"), b"mine too").unwrap();
    let a = index_of(&engine, id, "a.bin").await;
    let found = clash_of(engine.command(id, rename("New")).await);
    let answered = TorrentCommand::Rename { name: name("New"), clash: Some(Answered::all(Clash::Rename, found)) };
    engine.command(id, answered).await.unwrap();
    moved(&engine, id).await;
    assert_eq!(std::fs::read(downloads.join("New/a.bin")).unwrap(), b"mine");
    assert_eq!(std::fs::read(downloads.join("New/a (2).bin")).unwrap(), b"mine too");
    assert_eq!(std::fs::read(downloads.join("New/a (3).bin")).unwrap(), own["a.bin"], "the first number free");
    assert_eq!(std::fs::read(downloads.join("New/b.bin")).unwrap(), own["b.bin"]);
    assert_eq!(layout(&engine, id).await, [(a, FilePath::new("a (3).bin").unwrap())].into());

    engine.undo().await.unwrap();
    moved(&engine, id).await;
    assert_eq!(std::fs::read(file(dir.path(), "a.bin")).unwrap(), own["a.bin"], "back under its own name");
    assert_eq!(std::fs::read(file(dir.path(), "b.bin")).unwrap(), own["b.bin"]);
    assert!(!downloads.join("New/a (3).bin").exists());
    assert_eq!(std::fs::read(downloads.join("New/a.bin")).unwrap(), b"mine", "the person's stay");
    assert!(layout(&engine, id).await.is_empty());
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}

/// A Place answered Use existing for the rest and a name for b.bin: a's there is taken, b goes beside
/// what's there under its name, c (nothing there) as asked; the map says where each is.
#[tokio::test(flavor = "multi_thread")]
async fn a_place_answered_per_file_does_for_each_file_what_its_choice_says() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let own = own(dir.path());
    let season = dir.path().join("downloads/pack/S");
    std::fs::create_dir_all(&season).unwrap();
    std::fs::write(season.join("a.bin"), b"mine a").unwrap();
    std::fs::write(season.join("b.bin"), b"mine b").unwrap();
    let [a, b, c] = [index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await, index_of(&engine, id, "c.bin").await];
    let to: BTreeMap<usize, FilePath> =
        [(a, "S/a.bin"), (b, "S/b.bin"), (c, "S/c.bin")].map(|(i, p)| (i, FilePath::new(p).unwrap())).into();
    let found = clash_of(engine.command(id, TorrentCommand::PlaceFiles { to: to.clone(), clash: None }).await);
    let answer = Answered { rest: Clash::UseExisting, files: [(b, Choice::Rename { name: name("b2.bin") })].into(), found };
    engine.command(id, TorrentCommand::PlaceFiles { to, clash: Some(answer) }).await.unwrap();
    moved(&engine, id).await;
    until(&engine, id, |s| *s != Status::Checking).await;
    assert_eq!(std::fs::read(season.join("a.bin")).unwrap(), b"mine a", "Use existing: theirs taken");
    assert_eq!(std::fs::read(season.join("b.bin")).unwrap(), b"mine b", "Rename: theirs stays");
    assert_eq!(std::fs::read(season.join("b2.bin")).unwrap(), own["b.bin"]);
    assert_eq!(std::fs::read(season.join("c.bin")).unwrap(), own["c.bin"]);
    assert_eq!(trashed(dir.path()), [own["a.bin"].clone()].into(), "its own a, taken over");
    let placed = |p: &str| FilePath::new(p).unwrap();
    assert_eq!(layout(&engine, id).await, [(a, placed("S/a.bin")), (b, placed("S/b2.bin")), (c, placed("S/c.bin"))].into());
    engine.stop().await;
}
