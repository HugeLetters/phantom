//! #1407: a torrent's files are opened before librqbit is given it, on their drive's own thread, as
//! librqbit makes a torrent's storage with its whole session locked: one open that hung there, on a drive
//! that's dying, held up every torrent at the next call to librqbit.

use super::super::drives;
use super::super::files::{Factory, Gate, InitIn, init_in};
use super::super::machine::librqbit::Lib;
use super::*;

/// How long a command to a torrent elsewhere is given: a held open answers it in no time.
const ANSWERED_WITHIN: Duration = Duration::from_secs(15);

/// Every open of a torrent's files in `at` waiting at `gate` while it's held.
fn holding(at: PathBuf, gate: Arc<Gate>) -> InitIn {
    Arc::new(move |destination, open| {
        if destination == at {
            gate.wait();
        }
        init_in(destination, open)
    })
}

/// An engine with a Seeding torrent elsewhere, whose opens in `downloads` wait at a gate.
struct Held {
    engine: Engine,
    elsewhere: u64,
    downloads: PathBuf,
    gate: Opens,
    /// Keeps the drive's patience: soon silent while it's held.
    patience: drives::Silence,
}

async fn engine_holding(dir: &Path) -> Held {
    let downloads = dir.join("downloads");
    std::fs::create_dir_all(&downloads).unwrap();
    let gate = Arc::new(Gate::default());
    let engine = engine_factory(dir, Factory::new(holding(downloads.clone(), gate.clone()))).await;
    let elsewhere = add_to(&engine, complete_torrent_in(dir, "other", 7).await, false, &dir.join("other")).await.unwrap().id;
    wait_for(&engine, elsewhere, Status::Seeding).await;
    let patience = drives::silence(&downloads, drives::PATIENCE);
    patience.answers(true);
    Held { engine, elsewhere, downloads, gate: Opens(gate), patience }
}

impl Held {
    async fn waits(&self) {
        assert!(eventually(10, || self.gate.0.waiting()).await, "nothing is opened");
        self.patience.waited_for(drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) });
    }

    /// The open goes on, and the drive answers.
    fn opens(&self) {
        self.patience.waited_for(drives::PATIENCE);
        self.gate.0.hold(false);
    }

    /// A Check of the torrent elsewhere, which takes it out of librqbit and adds it back, is answered.
    async fn elsewhere_goes_on(&self) {
        let checked = tokio::time::timeout(ANSWERED_WITHIN, self.engine.command(self.elsewhere, TorrentCommand::Check)).await;
        assert!(self.gate.0.waiting(), "the open is still held");
        if checked.is_err() {
            self.gate.0.hold(false);
        }
        assert!(matches!(checked, Ok(Ok(()))), "a Check of a torrent elsewhere: {checked:?}");
        wait_for(&self.engine, self.elsewhere, Status::Seeding).await;
    }
}

/// A new torrent whose files' open hangs holds up no other.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_adds_held_open_holds_up_no_torrent_elsewhere() {
    let dir = temp();
    let held = engine_holding(dir.path()).await;
    let source = complete_torrent(dir.path()).await;
    held.gate.0.hold(true);
    let id = held.engine.add(super::super::fetched(source).await.unwrap(), false, parsed(&held.downloads)).await.unwrap().id;
    held.waits().await;
    held.elsewhere_goes_on().await;
    held.opens();
    wait_for(&held.engine, id, Status::Seeding).await;
    held.engine.stop().await;
}

/// Nor does one added back: ⌘Z of its Remove.
#[tokio::test(flavor = "multi_thread")]
async fn an_add_backs_held_open_holds_up_no_torrent_elsewhere() {
    let dir = temp();
    let held = engine_holding(dir.path()).await;
    let id = add(&held.engine, &held.downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&held.engine, id, Status::Seeding).await;
    held.engine.command(id, TorrentCommand::Remove).await.unwrap();
    held.gate.0.hold(true);
    let undone = tokio::spawn(held.engine.undo_later());
    held.waits().await;
    held.elsewhere_goes_on().await;
    held.opens();
    undone.await.unwrap().unwrap();
    wait_for(&held.engine, id, Status::Seeding).await;
    held.engine.stop().await;
}

/// Every file under the drive's folder and the Trash, with its bytes.
fn on_disk(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files: Vec<_> = ["downloads", "to", "trash"]
        .iter()
        .flat_map(|f| {
            super::moving::bytes_in(&dir.join(f)).into_iter().map(|(path, bytes)| (Path::new(f).join(path), bytes)).collect::<Vec<_>>()
        })
        .collect();
    files.sort();
    files
}

/// A torrent of `held`'s whose Check, answered, is held at the open of its files.
async fn checked_and_held(dir: &Path, held: &Held) -> u64 {
    let id = add(&held.engine, &held.downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&held.engine, id, Status::Seeding).await;
    held.gate.0.hold(true);
    let checked = tokio::time::timeout(ANSWERED_WITHIN, held.engine.command(id, TorrentCommand::Check)).await;
    checked.expect("its Check is answered").unwrap();
    held.waits().await;
    id
}

/// What's asked of a torrent whose files' open hangs, on a drive in its first seconds of silence (#835): what
/// touches no file of it is done, the rest is refused, and none of its files changes. It's back by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrents_own_commands_during_a_held_open_are_answered_and_change_no_file() {
    let commands = |dir: &Path| {
        [
            (TorrentCommand::Pause, true),
            (TorrentCommand::SetPriority { files: vec![0], priority: Priority::High }, true),
            (TorrentCommand::Remove, true),
            (TorrentCommand::Check, false),
            (TorrentCommand::Delete, false),
            (super::moving::move_to(&dir.join("to")), false),
            (TorrentCommand::Rename { name: proto::FileName::new("renamed").unwrap(), clash: None }, false),
            (TorrentCommand::TrashFiles { files: vec![0] }, false),
        ]
    };
    side_by_side(4, 0..8, |n: usize| async move {
        let dir = temp();
        std::fs::create_dir_all(dir.path().join("to")).unwrap();
        let held = engine_holding(dir.path()).await;
        let id = checked_and_held(dir.path(), &held).await;
        let before = on_disk(dir.path());
        let (command, done) = commands(dir.path())[n].clone();
        let answer = tokio::time::timeout(ANSWERED_WITHIN, held.engine.command(id, command.clone())).await;
        let answer = answer.unwrap_or_else(|_| panic!("{command:?} isn't answered"));
        assert!(held.gate.0.waiting(), "the open is still held");
        assert_eq!(answer.is_ok(), done, "{command:?}: {answer:?}");
        if !done {
            assert!(matches!(refusal(answer), (_, TorrentRefusal::DestinationUnavailable { .. })), "{command:?}");
        }
        assert_eq!(on_disk(dir.path()), before, "{command:?} changes no file");
        held.opens();
        match command {
            TorrentCommand::Remove => {
                settled(&held.engine).await;
                assert!(held.engine.listing().await.iter().all(|t| t.id != id));
                let id = add(&held.engine, &held.downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
                wait_for(&held.engine, id, Status::Seeding).await;
            }
            TorrentCommand::Pause => wait_for(&held.engine, id, Status::Done { reached: None }).await,
            _ => wait_for(&held.engine, id, Status::Seeding).await,
        }
        assert_eq!(on_disk(dir.path()), before, "{command:?} changed no file");
        held.engine.stop().await;
    })
    .await;
}

/// A new torrent removed while its files' open hangs is gone at once, and librqbit never gets it.
#[tokio::test(flavor = "multi_thread")]
async fn a_remove_during_a_first_adds_held_open_leaves_nothing() {
    let dir = temp();
    let held = engine_holding(dir.path()).await;
    let source = complete_torrent(dir.path()).await;
    let before = on_disk(dir.path());
    held.gate.0.hold(true);
    let id = held.engine.add(super::super::fetched(source).await.unwrap(), false, parsed(&held.downloads)).await.unwrap().id;
    held.waits().await;
    let removed = tokio::time::timeout(ANSWERED_WITHIN, held.engine.command(id, TorrentCommand::Remove)).await;
    removed.expect("answered").unwrap();
    assert!(held.gate.0.waiting(), "the open is still held");
    held.opens();
    settled(&held.engine).await;
    assert_eq!(held.engine.listing().await.len(), 1, "only the one elsewhere");
    assert_eq!(held.engine.inspect(|a| a.session.with_torrents(|all| all.count())).await, 1, "nor has librqbit it");
    assert_eq!(on_disk(dir.path()), before);
    held.engine.stop().await;
}

/// A stop, or a crash, waits for no held open, of a new torrent or one added back, and changes no file; the
/// next start takes the torrent up once the drive answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_or_a_crash_waits_for_no_held_open() {
    side_by_side(4, [(false, false), (false, true), (true, false), (true, true)], |(first, crash)| async move {
        let dir = temp();
        let held = engine_holding(dir.path()).await;
        let id = match first {
            true => {
                let source = super::super::fetched(complete_torrent(dir.path()).await).await.unwrap();
                held.gate.0.hold(true);
                let id = held.engine.add(source, false, parsed(&held.downloads)).await.unwrap().id;
                held.waits().await;
                id
            }
            false => checked_and_held(dir.path(), &held).await,
        };
        let before = on_disk(dir.path());
        let ending = async {
            match crash {
                true => held.engine.kill().await,
                false => held.engine.stop().await,
            }
        };
        tokio::time::timeout(ANSWERED_WITHIN, ending).await.expect("it waits for the open");
        assert!(held.gate.0.waiting(), "the open is still held");
        assert_eq!(on_disk(dir.path()), before);
        let Held { engine: old, gate, .. } = held;
        drop(old);
        let next = engine(dir.path()).await;
        gate.0.hold(false);
        // One without its info isn't kept: a start lists none.
        if !first {
            wait_for(&next, id, Status::Seeding).await;
        }
        assert_eq!(on_disk(dir.path()), before);
        next.stop().await;
    })
    .await;
}

/// A torrent's add-back between two slices of opening its files, one a slice.
struct BetweenSlices {
    engine: Engine,
    id: u64,
    elsewhere: u64,
    gate: Opens,
    /// Its first file, which the first slice opened, and its last.
    files: [PathBuf; 2],
}

/// [`BetweenSlices`], the torrent Seeding before, added back by `by`.
async fn between_slices(dir: &Path, by: TorrentCommand) -> BetweenSlices {
    let engine = engine(dir).await;
    let elsewhere = add_to(&engine, complete_torrent_in(dir, "other", 7).await, false, &dir.join("other")).await.unwrap().id;
    let id = add(&engine, &dir.join("downloads"), complete_torrent(dir).await, false).await.unwrap().id;
    for id in [id, elsewhere] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    let details = engine.details(id).await.unwrap();
    let files = [&details.files[0], &details.files[2]].map(|f| details.location.join(&f.path));
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_slices.clone()
        })
        .await;
    gate.hold(true);
    let gate = Opens(gate);
    engine.command(id, by.clone()).await.unwrap();
    if by == TorrentCommand::Remove {
        drop(tokio::spawn(engine.undo_later()));
    }
    assert!(eventually(10, || gate.0.waiting()).await, "its files are opened in one go");
    assert!(engine.inspect(move |a| matches!(a.torrents[&id].lib, Lib::Opening(_))).await);
    BetweenSlices { engine, id, elsewhere, gate, files }
}

/// Between two slices no file is held open, so a drive can be ejected; other torrents go on, and the torrent's
/// own commands wait for its files, then do as asked.
#[tokio::test(flavor = "multi_thread")]
async fn between_slices_no_file_is_open_and_only_the_torrents_own_commands_wait() {
    side_by_side(3, [TorrentCommand::Pause, TorrentCommand::Remove, TorrentCommand::Delete], |command| async move {
        let dir = temp();
        let BetweenSlices { engine, id, elsewhere, gate, files: [first, _] } = between_slices(dir.path(), TorrentCommand::Check).await;
        assert_eq!(super::super::storage::open_on(&first)(), 0, "closed again");
        let mut done = Box::pin(engine.sent(id, command.clone()).await);
        let checked = tokio::time::timeout(ANSWERED_WITHIN, engine.command(elsewhere, TorrentCommand::Check)).await;
        // Its own files are opened a slice at a time too: held as it's added back.
        assert!(matches!(checked, Ok(Ok(()))), "a torrent elsewhere: {checked:?}");
        settled(&engine).await;
        assert!(unanswered(&mut done).await, "{command:?} waits");
        assert!(first.exists(), "{command:?} touches nothing yet");
        gate.0.hold(false);
        done.await.unwrap();
        assert_eq!(first.exists(), command != TorrentCommand::Delete);
        wait_for(&engine, elsewhere, Status::Seeding).await;
        if command == TorrentCommand::Pause {
            wait_for(&engine, id, Status::Done { reached: None }).await;
        }
        engine.stop().await;
    })
    .await;
}

/// A file edited once it was opened, before the others are: its note keeps it as it was before (rule 10), so the
/// next start checks it, if the check that follows didn't. The edit stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_between_slices_is_checked() {
    use crate::platform::fs::FileExt;
    side_by_side(2, [TorrentCommand::Check, TorrentCommand::Remove], |by| async move {
        let dir = temp();
        let BetweenSlices { engine: first_run, id, gate, files: [first, _], .. } = between_slices(dir.path(), by.clone()).await;
        std::fs::OpenOptions::new().write(true).open(&first).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
        gate.0.hold(false);
        until_actor(&first_run, "its files are opened", move |a| !matches!(a.torrents[&id].lib, Lib::Opening(_))).await;
        if by == TorrentCommand::Check {
            wait_for(&first_run, id, Status::FilesDontMatch).await;
        }
        first_run.stop().await;
        let next = engine(dir.path()).await;
        wait_for(&next, id, Status::FilesDontMatch).await;
        assert_eq!(std::fs::read(&first).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
        next.stop().await;
    })
    .await;
}

/// A file deleted between slices, opened already or not yet, is Missing files, and not made again (#757).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_gone_between_slices_is_missing() {
    side_by_side(2, [0, 1], |n: usize| async move {
        let dir = temp();
        let BetweenSlices { engine, id, gate, files, .. } = between_slices(dir.path(), TorrentCommand::Remove).await;
        let goes = &files[n];
        std::fs::remove_file(goes).unwrap();
        gate.0.hold(false);
        wait_for(&engine, id, Status::MissingFiles).await;
        settled(&engine).await;
        assert!(!goes.exists(), "not made again");
        engine.stop().await;
    })
    .await;
}

/// The destination goes between slices, or its drive stops answering: the torrent's back once that is, none of
/// it asked of the drive by the actor itself, and what was opened before is opened anew.
#[tokio::test(flavor = "multi_thread")]
async fn a_destination_that_goes_between_slices_is_waited_for() {
    side_by_side(2, [false, true], |silent| async move {
        let dir = temp_taken_out();
        let BetweenSlices { engine, id, elsewhere, gate, .. } = between_slices(dir.path(), TorrentCommand::Check).await;
        let downloads = dir.path().join("downloads");
        let before = super::moving::bytes_in(&downloads);
        let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_millis(500) };
        let silence = silent.then(|| drives::silence(&downloads, patience));
        if !silent {
            take_away(&downloads);
        }
        gate.0.hold(false);
        until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
        let checked = tokio::time::timeout(ANSWERED_WITHIN, engine.command(elsewhere, TorrentCommand::Check)).await;
        assert!(matches!(checked, Ok(Ok(()))), "a torrent elsewhere: {checked:?}");
        match &silence {
            Some(silence) => {
                assert_eq!(silence.outside(), 0, "asked on the drive's thread alone");
                silence.answers(true);
            }
            None => bring_back(&downloads),
        }
        wait_for(&engine, id, Status::Seeding).await;
        assert_eq!(super::moving::bytes_in(&downloads), before);
        engine.stop().await;
    })
    .await;
}

/// Another folder put at the destination between slices, with files of the same bytes: they're opened from the
/// first on, checked, and none is written over.
#[tokio::test(flavor = "multi_thread")]
async fn another_folder_put_at_the_destination_between_slices_is_looked_at_anew() {
    let dir = temp_taken_out();
    let BetweenSlices { engine, id, gate, .. } = between_slices(dir.path(), TorrentCommand::Remove).await;
    let downloads = dir.path().join("downloads");
    let before = super::moving::bytes_in(&downloads);
    std::fs::rename(&downloads, dir.path().join("away")).unwrap();
    for (path, bytes) in &before {
        std::fs::create_dir_all(downloads.join(path).parent().unwrap()).unwrap();
        std::fs::write(downloads.join(path), bytes).unwrap();
    }
    gate.0.hold(false);
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding);
    assert_eq!(super::moving::bytes_in(&downloads), before);
    engine.stop().await;
}

/// A file replaced by hand while its torrent was off the list: the check in full that Phantom decides on as it's
/// added back is shown from the first slice on, not only once librqbit has the torrent.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_in_full_is_shown_between_slices() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let details = engine.details(id).await.unwrap();
    let first = details.location.join(&details.files[0].path);
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let copy = dir.path().join("copy");
    std::fs::copy(&first, &copy).unwrap();
    std::fs::rename(&copy, &first).unwrap();
    let gate = engine
        .inspect(|a| {
            a.hooks.slice = Some(Duration::ZERO);
            a.hooks.between_slices.clone()
        })
        .await;
    gate.hold(true);
    let gate = Opens(gate);
    let undone = tokio::spawn(engine.undo_later());
    assert!(eventually(10, || gate.0.waiting()).await, "its files are opened in one go");
    wait_for(&engine, id, Status::Checking).await;
    assert!(gate.0.waiting(), "its files are opened still");
    gate.0.hold(false);
    undone.await.unwrap().unwrap();
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}
