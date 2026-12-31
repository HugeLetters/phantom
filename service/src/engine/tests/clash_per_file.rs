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

/// Two files given one name in its two Unicode forms (#1410), whatever the client took them for: refused
/// where the drive keeps one name for both, nothing moved nor trashed; elsewhere both go, each under its own.
#[tokio::test(flavor = "multi_thread")]
async fn two_files_given_one_name_in_two_unicode_forms_never_meet() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let own = own(dir.path());
    let elsewhere = dir.path().join("elsewhere");
    let at = |n: &str| elsewhere.join("pack").join(n);
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    for n in ["a.bin", "b.bin"] {
        std::fs::write(at(n), format!("mine {n}")).unwrap();
    }
    let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
    let (composed, decomposed) = ("Caf\u{e9}.bin", "Cafe\u{301}.bin");
    let found = clash_of(engine.command(id, move_to(&elsewhere)).await);
    let files = [(a, Choice::Rename { name: name(composed) }), (b, Choice::Rename { name: name(decomposed) })].into();
    let answer = Answered { rest: Clash::Replace, files, found };
    let to = AbsolutePath::new(&elsewhere).unwrap();
    let moving = engine.command(id, TorrentCommand::Move { to, clash: Some(answer), name: None }).await;
    if cfg!(target_os = "macos") {
        // The one named second, in the torrent's order.
        let path = AbsolutePath::new(at(if a < b { decomposed } else { composed })).unwrap();
        assert_eq!(refusal(moving).1, TorrentRefusal::NameTaken { path });
        assert!(file(dir.path(), "a.bin").exists() && file(dir.path(), "b.bin").exists(), "nothing moved");
        assert!(!at(composed).exists());
    } else {
        moving.unwrap();
        moved(&engine, id).await;
        assert_eq!(std::fs::read(at(composed)).unwrap(), own["a.bin"]);
        assert_eq!(std::fs::read(at(decomposed)).unwrap(), own["b.bin"]);
    }
    for n in ["a.bin", "b.bin"] {
        assert_eq!(std::fs::read(at(n)).unwrap(), format!("mine {n}").as_bytes(), "theirs stays");
    }
    assert!(trashed(dir.path()).is_empty());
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

/// A file a Move to Trash left stubbed keeps its own path: a name given there is refused, not numbered.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_given_is_never_another_files_own_path() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let [a, b] = [index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await];
    engine.command(id, TorrentCommand::TrashFiles { files: vec![b] }).await.unwrap();
    let elsewhere = dir.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("pack")).unwrap();
    std::fs::write(elsewhere.join("pack/a.bin"), b"mine").unwrap();
    let found = clash_of(engine.command(id, move_to(&elsewhere)).await);
    let answer = Answered { rest: Clash::Replace, files: [(a, Choice::Rename { name: name("b.bin") })].into(), found };
    let to = AbsolutePath::new(&elsewhere).unwrap();
    let taken = engine.command(id, TorrentCommand::Move { to, clash: Some(answer), name: None }).await;
    assert_eq!(refusal(taken).1, TorrentRefusal::NameTaken { path: AbsolutePath::new(elsewhere.join("pack/b.bin")).unwrap() });
    engine.stop().await;
}

/// A torrent of one file is renamed in the folder it goes to: a name given there that's another listed
/// torrent's folder is refused, though nothing is there now.
#[tokio::test(flavor = "multi_thread")]
#[cfg_attr(windows, ignore = "a folder with an open file in it can't be renamed on Windows (docs/platform-parity.md)")]
async fn a_name_given_to_a_torrent_of_one_file_is_never_another_torrents_folder() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = engine(dir.path()).await;
    let pack = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, pack, Status::Seeding).await;
    let id = add(&engine, &downloads, super::renaming::one_file(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    std::fs::rename(downloads.join("pack"), dir.path().join("aside")).unwrap();
    wait_for(&engine, pack, Status::MissingFiles).await;
    std::fs::write(downloads.join("new.bin"), b"mine").unwrap();
    let found = clash_of(engine.command(id, rename("new.bin")).await);
    let answer = Answered { rest: Clash::Replace, files: [(0, Choice::Rename { name: name("pack") })].into(), found };
    let taken = engine.command(id, TorrentCommand::Rename { name: name("new.bin"), clash: Some(answer) }).await;
    assert_eq!(refusal(taken).1, TorrentRefusal::NameTaken { path: AbsolutePath::new(downloads.join("pack")).unwrap() });
    assert!(downloads.join("one.bin").exists() && !downloads.join("pack").exists(), "nothing moved");
    engine.stop().await;
}

/// Where a crash cuts a Move or a Rename short.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cut {
    /// Written ahead, the torrent still in librqbit.
    WrittenAhead,
    /// As its files are staged.
    Staging,
    /// Every file staged, as they take their places.
    Placing,
    /// The old files gone, the record not saying it's over.
    Moved,
}

/// A crash in a Move or a Rename whose answer renames a file under a name given and another under a
/// number: the next start puts it all back under its own names, or finishes it under the new ones, and
/// the record's map says which. The person's files at the names it went beside are never touched.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_mid_move_with_files_renamed_is_put_back_or_finished_at_the_start() {
    let cuts = [Cut::WrittenAhead, Cut::Staging, Cut::Placing, Cut::Moved];
    super::side_by_side(4, cuts.into_iter().flat_map(|cut| [(cut, false), (cut, true)]), cut_short).await;
}

async fn cut_short((cut, renames): (Cut, bool)) {
    let case = format!("{cut:?}, a Rename {renames}");
    let dir = temp();
    let dir = dir.path();
    let old = dir.join("downloads/pack");
    let new = if renames { dir.join("downloads/New") } else { dir.join("elsewhere/pack") };
    std::fs::create_dir_all(&new).unwrap();
    for n in ["a.bin", "b.bin"] {
        std::fs::write(new.join(n), format!("mine {n}")).unwrap();
    }
    let theirs = bytes_in(&new);
    let command = |clash| match renames {
        true => TorrentCommand::Rename { name: name("New"), clash },
        false => TorrentCommand::Move { to: AbsolutePath::new(dir.join("elsewhere")).unwrap(), clash, name: None },
    };
    let (id, a, b, before) = {
        let engine = engine(dir).await;
        let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
        let before = bytes_in(&old);
        let found = clash_of(engine.command(id, command(None)).await);
        let files = [(a, Choice::Rename { name: name("a mine.bin") })].into();
        let answered = command(Some(Answered { rest: Clash::Rename, files, found }));
        let (gate, crashed) = (super::super::trash::Gate::default(), std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let (held, hold) = (gate.clone(), crashed.clone());
        engine
            .inspect(move |a| match cut {
                Cut::WrittenAhead => a.hooks.move_hold.crash_before_take_out = Some(hold),
                Cut::Staging => a.hooks.move_hold.gate = Some(held),
                Cut::Placing => a.hooks.move_hold.finish_gate = Some(held),
                Cut::Moved => a.hooks.move_hold.crash_once_moved = Some(hold),
            })
            .await;
        match cut {
            Cut::WrittenAhead | Cut::Moved => super::moving::crashes(&engine, id, answered, &crashed).await,
            Cut::Staging | Cut::Placing => {
                super::super::trash::hold(&gate, true);
                let moving = tokio::spawn(engine.command_later(id, answered));
                super::held_at_the_gate(&gate).await;
                engine.kill().await;
                super::super::trash::abandon(&gate);
                let _ = moving.await;
            }
        }
        (id, a, b, before)
    };
    let engine = engine(dir).await;
    moved(&engine, id).await;
    wait_for(&engine, id, Status::Seeding).await;
    let files = engine.details(id).await.unwrap().files;
    let listed = [a, b].map(|i| files[i].path.to_string_lossy().into_owned());
    if matches!(cut, Cut::WrittenAhead | Cut::Staging) {
        assert_eq!(bytes_in(&old), before, "{case}: back under its own names");
        assert_eq!(bytes_in(&new), theirs, "{case}: the person's alone there");
        assert!(layout(&engine, id).await.is_empty(), "{case}");
        assert_eq!(listed, ["a.bin", "b.bin"], "{case}");
    } else {
        let mut want = theirs;
        let own = [("a.bin", "a mine.bin"), ("b.bin", "b (2).bin"), ("c.bin", "c.bin")];
        want.extend(own.map(|(was, now)| (now.into(), before[Path::new(was)].clone())));
        assert_eq!(bytes_in(&new), want, "{case}: finished, beside the person's");
        assert!(!old.exists(), "{case}: nothing left at the old place");
        let map = [(a, "a mine.bin"), (b, "b (2).bin")].map(|(i, p)| (i, FilePath::new(p).unwrap()));
        assert_eq!(layout(&engine, id).await, map.into(), "{case}");
        assert_eq!(listed, ["a mine.bin", "b (2).bin"], "{case}");
    }
    assert!(trashed(dir).is_empty(), "{case}: nothing in the Trash");
    engine.stop().await;
}
