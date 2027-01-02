//! #1599: a file cut short by hand, to less than Phantom had of it, isn't written into (rule 2), whatever adds its
//! torrent back or has it checked but the person's own Check: its torrent stops at Files don't match, and stays there.
//! A real peer has all of it, so what Phantom takes for its own is filled again.

use super::checks::bytes;
use super::moving::move_to;
use super::renaming::rename;
use super::*;

/// 64 KiB: four of the blocks a check looks for zeros in.
const PIECE: usize = 65536;
/// The person's own bytes.
const MINE: u8 = 0xee;

/// What the person leaves of a.bin, which had four pieces: its first 3 bytes, or its first piece and 40,000 bytes of their own.
const LEFT: [bool; 2] = [false, true];

fn left(own_end: bool, a: &[u8]) -> Vec<u8> {
    if own_end { [&a[..PIECE], &[MINE; 40_000]].concat() } else { a[..3].to_vec() }
}

/// When it's cut.
#[derive(Debug, Clone, Copy, PartialEq)]
enum When {
    /// Before the step, its torrent at Files don't match.
    Before,
    /// As its torrent is to be added back, before any file is opened, and once one is.
    BeforeSlices,
    BetweenSlices,
    /// As librqbit samples what it's given.
    Sampling,
}

const WHENS: [When; 4] = [When::Before, When::BeforeSlices, When::BetweenSlices, When::Sampling];

/// What adds the torrent back.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Rename,
    UndoRename,
    Move,
    Place,
    CancelCheck,
    PauseResume,
    UndoRemove,
    DriveBack,
    /// A file set Off is deleted by hand.
    LetGo,
    Restart,
}

/// Edits the file at `path` in place to `left`.
fn leave(path: &Path, left: &[u8]) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).truncate(true).open(path).unwrap();
    file.write_all(left).unwrap();
}

/// A pack of three files, every one there, and a peer that has them.
async fn seeding(dir: &Path, reads: &Opens) -> (Arc<librqbit::Session>, Engine, u64, Vec<u8>) {
    let seeded = dir.join("seed/pack");
    std::fs::create_dir_all(&seeded).unwrap();
    let (a, b) = (bytes(4 * PIECE, 3), bytes(4 * PIECE, 5));
    std::fs::write(seeded.join("a.bin"), &a).unwrap();
    std::fs::write(seeded.join("b.bin"), &b).unwrap();
    std::fs::write(seeded.join("c.bin"), &b).unwrap();
    let (seeder, torrent, _, _) = seed(dir, &seeded, PIECE as u32).await;
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(downloads.join("pack")).unwrap();
    for name in ["a.bin", "b.bin", "c.bin"] {
        std::fs::copy(seeded.join(name), downloads.join("pack").join(name)).unwrap();
    }
    let engine = engine_gated(dir, &reads.0).await;
    let id = add(&engine, &downloads, AddSource::TorrentFile(torrent), false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    (seeder, engine, id, a)
}

/// Where a.bin of torrent `id` is.
async fn a_bin(engine: &Engine, id: u64) -> PathBuf {
    let paths = engine.inspect(move |a| a.torrents[&id].record.paths()).await;
    paths.into_iter().find(|p| p.ends_with("a.bin")).unwrap()
}

/// Stopped at Files don't match, the file at `path` as the person left it.
async fn stays(engine: &Engine, id: u64, theirs: &[u8], says: &str) {
    settled(engine).await;
    until(engine, id, |s| matches!(s, Status::FilesDontMatch | Status::Seeding)).await;
    settled(engine).await;
    let now = std::fs::read(a_bin(engine, id).await).unwrap();
    assert!(now == theirs, "{says}: {} bytes, not the {} the person left, or others", now.len(), theirs.len());
    assert_eq!(find(engine, id).await.status, Status::FilesDontMatch, "{says}");
}

/// a.bin is cut `when` its torrent is added back by `way`. Then the torrent is renamed, and the engine starts again.
async fn cut(way: Way, when: When, own_end: bool) {
    let says = format!("{way:?}, {when:?}, bytes of their own: {own_end}");
    let dir = temp_taken_out();
    let dir = dir.path();
    let reads = Opens(Arc::default());
    let (_seeder, mut engine, id, a) = seeding(dir, &reads).await;
    let downloads = dir.join("downloads");
    if way == Way::UndoRename {
        engine.command(id, rename("first")).await.unwrap();
        wait_for(&engine, id, Status::Seeding).await;
    }
    settled(&engine).await;
    let at = a_bin(&engine, id).await;
    let theirs = left(own_end, &a);
    if when == When::Before {
        leave(&at, &theirs);
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
    }
    let (first, between) = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            (a.hooks.before_slices.clone(), a.hooks.between_slices.clone())
        })
        .await;
    let (first, between) = (Opens(first), Opens(between));
    let hold = |on: bool| match when {
        When::Before => {}
        When::BeforeSlices => first.0.hold(on),
        When::BetweenSlices => between.0.hold(on),
        When::Sampling => reads.0.hold(on),
    };
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    // What comes before the add-back.
    match way {
        Way::CancelCheck => {
            reads.0.hold(true);
            engine.command(id, TorrentCommand::Check).await.unwrap();
            wait_for(&engine, id, Status::Checking).await;
            assert!(eventually(10, || reads.0.waiting()).await);
        }
        Way::PauseResume => engine.command(id, TorrentCommand::Pause).await.unwrap(),
        Way::UndoRemove => engine.command(id, TorrentCommand::Remove).await.unwrap(),
        Way::DriveBack => {
            take_away(&downloads);
            until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        }
        Way::LetGo => {
            let c = index_of(&engine, id, "c.bin").await;
            engine.command(id, TorrentCommand::SetPriority { files: vec![c], priority: Priority::Off }).await.unwrap();
            settled(&engine).await;
        }
        _ => {}
    }
    hold(true);
    let mut asked = None;
    match way {
        Way::Rename => asked = Some(engine.sent(id, rename("renamed")).await),
        Way::Move => asked = Some(engine.sent(id, move_to(&elsewhere)).await),
        Way::Place => {
            let b = index_of(&engine, id, "b.bin").await;
            let to = [(b, proto::FilePath::new("sub/b.bin").unwrap())].into();
            asked = Some(engine.sent(id, TorrentCommand::PlaceFiles { to, clash: None }).await);
        }
        Way::CancelCheck => {
            asked = Some(engine.sent(id, TorrentCommand::CancelCheck).await);
            // Handled before the check can end.
            engine.inspect(|_| ()).await;
            if when != When::Sampling {
                reads.0.hold(false);
            }
        }
        Way::PauseResume => {
            let refused = engine.command(id, TorrentCommand::Resume).await.expect_err("it asks first");
            assert!(matches!(super::deny::refusal_of(refused), TorrentRefusal::AsksFirst { .. }), "{says}");
        }
        Way::UndoRemove | Way::UndoRename => {}
        Way::DriveBack => bring_back(&downloads),
        Way::LetGo => std::fs::remove_file(downloads.join("pack/c.bin")).unwrap(),
        Way::Restart => {
            engine.stop().await;
            engine = engine_gated(dir, &reads.0).await;
        }
    }
    let undo = async {
        if matches!(way, Way::UndoRemove | Way::UndoRename) {
            engine.undo().await.unwrap();
        }
    };
    let cuts = async {
        let gate = match when {
            When::Before => return,
            When::BeforeSlices => &first.0,
            When::BetweenSlices => &between.0,
            When::Sampling => &reads.0,
        };
        assert!(eventually(15, || gate.waiting()).await, "{says}: never added back");
        let at = a_bin(&engine, id).await;
        leave(&at, &theirs);
        hold(false);
    };
    tokio::join!(undo, cuts);
    reads.0.hold(false);
    if let Some(asked) = asked {
        asked.await.unwrap();
    }
    stays(&engine, id, &theirs, &says).await;
    engine.command(id, rename("again")).await.unwrap();
    stays(&engine, id, &theirs, &format!("{says}, then a Rename")).await;
    engine.stop().await;
    let engine = super::engine(dir).await;
    stays(&engine, id, &theirs, &format!("{says}, then a Rename and a start")).await;
    engine.stop().await;
}

macro_rules! ways {
    ($($name:ident: $way:ident at $whens:expr,)*) => { $(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            let cases = $whens.into_iter().flat_map(|when| LEFT.map(|own_end| (when, own_end)));
            side_by_side(8, cases, |(when, own_end)| cut(Way::$way, when, own_end)).await;
        }
    )* };
}

ways! {
    a_cut_file_isnt_filled_after_a_rename: Rename at WHENS,
    a_cut_file_isnt_filled_after_the_undo_of_a_rename: UndoRename at WHENS,
    a_cut_file_isnt_filled_after_a_move: Move at WHENS,
    a_cut_file_isnt_filled_after_a_place: Place at WHENS,
    a_cut_file_isnt_filled_after_a_cancelled_check: CancelCheck at WHENS,
    a_cut_file_isnt_filled_after_the_undo_of_a_remove: UndoRemove at WHENS,
    a_cut_file_isnt_filled_as_its_drive_is_back: DriveBack at WHENS,
    a_cut_file_isnt_filled_as_another_is_let_go_of: LetGo at WHENS,
    // Nothing adds it back: the torrent stays in librqbit, and Resume asks (rule 4).
    a_cut_file_isnt_filled_by_a_pause_and_a_resume: PauseResume at [When::Before],
    // The gates between slices are set once the engine runs.
    a_cut_file_isnt_filled_by_a_start: Restart at [When::Before, When::Sampling],
}

/// Replace is still the way out: the person's file goes to the Trash whole, and the torrent downloads its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_replaced_goes_to_the_trash_and_the_torrent_seeds() {
    let dir = temp_taken_out();
    let dir = dir.path();
    let reads = Opens(Arc::default());
    let (_seeder, engine, id, a) = seeding(dir, &reads).await;
    let theirs = left(true, &a);
    leave(&a_bin(&engine, id).await, &theirs);
    wait_for(&engine, id, Status::FilesDontMatch).await;
    engine.command(id, rename("renamed")).await.unwrap();
    stays(&engine, id, &theirs, "renamed").await;
    engine.command(id, TorrentCommand::Replace { keep: BTreeSet::new(), asked: None }).await.unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    assert!(std::fs::read(a_bin(&engine, id).await).unwrap() == a, "the torrent's own");
    let trashed: Vec<Vec<u8>> = super::moving::bytes_in(&dir.join("trash")).into_values().collect();
    assert!(trashed == [theirs], "the person's, whole, in the Trash");
    engine.stop().await;
}

/// A crash, or a quit, as a cut file's torrent is renamed or moved: with its add-back held where the file is cut (`Before`: as librqbit
/// samples it), or, `checked`, once librqbit's check is over and nothing of it is noted yet.
async fn cut_then_ended(crash: bool, moves: bool, when: When, checked: bool) {
    let says = format!("a crash: {crash}, moves: {moves}, {when:?}, ended once it's checked: {checked}");
    let dir = temp_taken_out();
    let dir = dir.path();
    let reads = Opens(Arc::default());
    let (_seeder, engine, id, a) = seeding(dir, &reads).await;
    // Its first piece is among librqbit's sample: with some of it zeroed, every piece is checked, and the second is still its own.
    let theirs = if checked { [&vec![0; PIECE / 4], &a[PIECE / 4..2 * PIECE]].concat() } else { left(true, &a) };
    if when == When::Before {
        leave(&a_bin(&engine, id).await, &theirs);
        wait_for(&engine, id, Status::FilesDontMatch).await;
        settled(&engine).await;
    }
    let (first, between) = engine
        .inspect(move |a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.noting_held = checked;
            (a.hooks.before_slices.clone(), a.hooks.between_slices.clone())
        })
        .await;
    let (first, between) = (Opens(first), Opens(between));
    let gate = match when {
        When::BeforeSlices => &first,
        When::BetweenSlices => &between,
        When::Before | When::Sampling => &reads,
    };
    gate.0.hold(true);
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let asked = engine.sent(id, if moves { move_to(&elsewhere) } else { rename("renamed") }).await;
    // Files don't match already, it's not added back at all.
    if when == When::Before {
        asked.await.unwrap();
        settled(&engine).await;
    } else {
        assert!(eventually(15, || gate.0.waiting()).await, "{says}: never added back");
        leave(&a_bin(&engine, id).await, &theirs);
    }
    if checked {
        gate.0.hold(false);
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        // librqbit's sample can miss a cut file: then it checks nothing, and a size check stops it.
        while !engine.inspect(move |a| a.check_over_unnoted(id)).await && find(&engine, id).await.status != Status::FilesDontMatch {
            assert!(std::time::Instant::now() < deadline, "{says}: never checked");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Polled, and its record saved, as it's still not noted.
        engine.inspect(move |a| a.torrents.get_mut(&id).unwrap().keep_had()).await;
    }
    // Told before anything is let go of, so it ends as it is.
    let ends = async {
        match crash {
            true => engine.kill().await,
            false => engine.stop().await,
        }
    };
    let opens = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        gate.0.hold(false);
    };
    tokio::join!(ends, opens);
    drop(engine);
    let engine = super::engine(dir).await;
    stays(&engine, id, &theirs, &says).await;
    engine.stop().await;
}

async fn a_cut_file_isnt_filled_after_the_engine_ends(crash: bool) {
    let cases = [false, true].into_iter().flat_map(|moves| WHENS.map(|when| (moves, when, false)));
    let checked = [false, true].map(|moves| (moves, When::Sampling, true));
    side_by_side(8, cases.chain(checked), |(moves, when, checked)| cut_then_ended(crash, moves, when, checked)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_isnt_filled_after_a_crash() {
    a_cut_file_isnt_filled_after_the_engine_ends(true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_isnt_filled_after_a_quit() {
    a_cut_file_isnt_filled_after_the_engine_ends(false).await;
}

/// What has the torrent checked with nobody asking for it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Unasked {
    UndoDelete,
    /// The undo of another file's Move to Trash.
    UndoTrash,
    /// Its drive back, another of its files replaced meanwhile.
    DriveBack,
}

/// #1649: a crash, or a quit, during a check of every piece nobody asked for, a.bin cut before it (its torrent at Files
/// don't match) or during it. The next start knows what was had of it.
async fn ended_as_its_checked(crash: bool, by: Unasked, before: bool) {
    let says = format!("a crash: {crash}, checked by {by:?}, cut before: {before}");
    let dir = temp_taken_out();
    let dir = dir.path();
    let reads = Opens(Arc::default());
    let (_seeder, engine, id, a) = seeding(dir, &reads).await;
    let (downloads, theirs) = (dir.join("downloads"), left(true, &a));
    let at = a_bin(&engine, id).await;
    if before {
        leave(&at, &theirs);
        wait_for(&engine, id, Status::FilesDontMatch).await;
    }
    settled(&engine).await;
    let b = index_of(&engine, id, "b.bin").await;
    match by {
        Unasked::UndoDelete => engine.command(id, TorrentCommand::Delete).await.unwrap(),
        Unasked::UndoTrash => engine.command(id, TorrentCommand::TrashFiles { files: vec![b] }).await.unwrap(),
        Unasked::DriveBack => {
            std::fs::write(dir.join("b.bin"), vec![MINE; 4 * PIECE]).unwrap();
            take_away(&downloads);
            until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        }
    }
    reads.0.hold(true);
    match by {
        Unasked::UndoDelete | Unasked::UndoTrash => drop(engine.undo().await.unwrap()),
        Unasked::DriveBack => {
            std::fs::rename(dir.join("b.bin"), downloads.with_extension("away").join("pack/b.bin")).unwrap();
            bring_back(&downloads);
        }
    }
    assert!(eventually(15, || reads.0.waiting()).await, "{says}: never checked");
    wait_for(&engine, id, Status::Checking).await;
    settled(&engine).await;
    if !before {
        leave(&at, &theirs);
    }
    let ends = async {
        match crash {
            true => engine.kill().await,
            false => engine.stop().await,
        }
    };
    let opens = async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        reads.0.hold(false);
    };
    tokio::join!(ends, opens);
    drop(engine);
    let engine = super::engine(dir).await;
    stays(&engine, id, &theirs, &says).await;
    engine.stop().await;
}

macro_rules! ended_as_its_checked {
    ($($name:ident: $crash:literal, $by:ident, $before:literal;)*) => { $(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            ended_as_its_checked($crash, Unasked::$by, $before).await;
        }
    )* };
}

ended_as_its_checked! {
    a_file_cut_before_a_deletes_undo_isnt_filled_after_a_crash_in_its_check: true, UndoDelete, true;
    a_file_cut_before_a_deletes_undo_isnt_filled_after_a_quit_in_its_check: false, UndoDelete, true;
    a_file_cut_in_a_deletes_undos_check_isnt_filled_after_a_crash: true, UndoDelete, false;
    a_file_cut_in_a_deletes_undos_check_isnt_filled_after_a_quit: false, UndoDelete, false;
    a_file_cut_before_anothers_trash_is_undone_isnt_filled_after_a_crash_in_its_check: true, UndoTrash, true;
    a_file_cut_before_anothers_trash_is_undone_isnt_filled_after_a_quit_in_its_check: false, UndoTrash, true;
    // Cut before its drive went, it's at Files don't match as the drive is back: nothing is checked.
    a_file_cut_in_the_check_of_a_drive_back_isnt_filled_after_a_crash: true, DriveBack, false;
    a_file_cut_in_the_check_of_a_drive_back_isnt_filled_after_a_quit: false, DriveBack, false;
}

/// #1958: a.bin, noted, is overwritten in place by something shorter, whole pieces of other bytes, and then read by a
/// check nobody asked for (the undo of a Delete). It's the person's: the next Delete leaves it where it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_cut_file_of_other_bytes_isnt_deleted_after_a_check_nobody_asked_for() {
    let dir = temp_taken_out();
    let dir = dir.path();
    let reads = Opens(Arc::default());
    let (_seeder, engine, id, _) = seeding(dir, &reads).await;
    let at = a_bin(&engine, id).await;
    let theirs = vec![MINE; 2 * PIECE];
    // Before that check begins, so the length it's read at is the one its note would keep.
    leave(&at, &theirs);
    wait_for(&engine, id, Status::FilesDontMatch).await;
    settled(&engine).await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    reads.0.hold(true);
    engine.undo().await.unwrap();
    assert!(eventually(15, || reads.0.waiting()).await, "never checked");
    reads.0.hold(false);
    stays(&engine, id, &theirs, "checked").await;
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(std::fs::read(&at).is_ok_and(|now| now == theirs), "the person's a.bin isn't where it was");
    engine.stop().await;
}

/// #1673: a file deleted by hand, its torrent's Check cut short by a crash or a quit: still missing at the next start,
/// and nothing makes it. Only a Check that ends gets it from nothing (ADR 0014).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_missing_before_a_check_that_a_crash_or_a_quit_cuts_short_is_still_missing() {
    side_by_side(2, [true, false], |crash| async move {
        let dir = temp_taken_out();
        let dir = dir.path();
        let reads = Opens(Arc::default());
        let (_seeder, engine, id, _) = seeding(dir, &reads).await;
        let at = dir.join("downloads/pack/b.bin");
        std::fs::remove_file(&at).unwrap();
        wait_for(&engine, id, Status::MissingFiles).await;
        reads.0.hold(true);
        engine.command(id, TorrentCommand::Check).await.unwrap();
        assert!(eventually(15, || reads.0.waiting()).await, "crash {crash}: never checked");
        wait_for(&engine, id, Status::Checking).await;
        if crash {
            engine.kill().await;
            reads.0.hold(false);
        } else {
            let gate = engine.stop_gate();
            gate.hold(true);
            tokio::join!(engine.stop(), async {
                stop_begun(&engine).await;
                reads.0.hold(false);
                gate.hold(false);
            });
        }
        drop(engine);
        let engine = super::engine(dir).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, Status::MissingFiles, "crash {crash}");
        assert!(!at.exists(), "crash {crash}: made again");
        engine.stop().await;
    })
    .await;
}
