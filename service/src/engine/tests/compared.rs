//! #1407, part 3: a torrent added back with the pieces librqbit saved, at a launch too, has its files compared with their
//! notes (rule 10) by what its first look and the opening of its files see: the engine asks the drive nothing for it, and
//! waits for none of it. A file cut, edited or replaced in between is found all the same.

use super::super::drives::{self, Patience};
use super::super::files::Factory;
use super::*;

/// One question for each of [`FILES`] takes longer than the drive is waited for, a slice of them doesn't.
const SLOW: Duration = Duration::from_millis(20);
const FILES: usize = 120;
const PATIENCE: Patience = Patience { wait: Duration::from_millis(1800), unavailable_after: Duration::from_secs(60) };

/// A torrent of `count` small files, all there in `folder/pack`.
async fn many_in(folder: &Path, count: usize) -> AddSource {
    let pack = folder.join("pack");
    std::fs::create_dir_all(&pack).unwrap();
    for n in 0..count {
        std::fs::write(pack.join(format!("f{n}")), [n as u8 | 1; 100]).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    AddSource::TorrentFile(librqbit::create_torrent(&pack, options, &spawner).await.unwrap().as_bytes().unwrap().to_vec())
}

/// What a launch came to for a torrent of many files nobody touched.
struct Launched {
    /// Till the engine was there.
    up: Duration,
    /// Till librqbit had the torrent, or it was Checking.
    added: Duration,
    checked: bool,
    /// The longest a command elsewhere waited meanwhile.
    elsewhere: Duration,
    waited: Vec<String>,
}

/// Launches Phantom with a torrent of `count` files, whole and as noted, on a drive that takes `each` a question, and another
/// elsewhere. Full checks are held, so a torrent that's checked stays Checking.
async fn launched(count: usize, each: Duration, patience: Patience) -> Launched {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = start::engine_at(dir, &gate, start::Ticks::Usual).await;
    let downloads = dir.join("downloads");
    let id = add(&engine, &downloads, many_in(&downloads, count).await, true).await.unwrap().id;
    let other = add(&engine, &dir.join("other"), complete_torrent_in(dir, "other", 7).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Done { reached: None }).await;
    wait_for(&engine, other, Status::Seeding).await;
    settled(&engine).await;
    engine.stop().await;

    gate.hold(true);
    let drive = drives::silence(&downloads, patience);
    drive.answers(true);
    drive.slow(each);
    let begun = std::time::Instant::now();
    let engine = start::engine_at(dir, &gate, start::Ticks::Usual).await;
    let up = begun.elapsed();
    let (mut elsewhere, mut pauses) = (Duration::ZERO, true);
    let checked = loop {
        let asked = std::time::Instant::now();
        let command = if pauses { TorrentCommand::Pause } else { TorrentCommand::Resume };
        pauses = !pauses;
        engine.command(other, command).await.unwrap();
        elsewhere = elsewhere.max(asked.elapsed());
        let (had, checked) = engine
            .inspect(move |a| {
                let t = &a.torrents[&id];
                (t.lib.torrent().is_some(), matches!(t.lifecycle.phase, lifecycle::Phase::Checking { .. }))
            })
            .await;
        if had || checked {
            break checked;
        }
        assert!(begun.elapsed() < Duration::from_secs(150), "never added: {:?}", find(&engine, id).await);
    };
    let launched = Launched { up, added: begun.elapsed(), checked, elsewhere, waited: drive.who_waited() };
    drive.slow(Duration::ZERO);
    gate.hold(false);
    engine.stop().await;
    launched
}

/// Nobody touched its files, and its drive answers every question: it isn't checked, and the engine waited out none.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_of_many_files_on_a_slow_drive_isnt_checked_at_a_launch() {
    let launched = launched(FILES, SLOW, PATIENCE).await;
    assert!(!launched.checked, "checked in full, though nobody touched it");
    assert_eq!(launched.waited, Vec::<String>::new(), "the engine waited for the drive");
}

/// A launch with a torrent of `FILES` (1500) files on a drive that takes `EACH_MS` (4) a question. By hand:
/// `--run-ignored only -E 'test(/a_launch_measured/)'`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_launch_measured() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (files, each) = (env("FILES", 1500) as usize, Duration::from_millis(env("EACH_MS", 4)));
    let Launched { up, added, checked, elsewhere, waited } = launched(files, each, drives::PATIENCE).await;
    println!(
        "MEASURED files={files} each={each:?}: up in {up:?}, added in {added:?}, checked in full: {checked}, elsewhere {elsewhere:?} at most, waited out {waited:?}"
    );
    let (back, waited) = added_back(files, each, drives::PATIENCE).await;
    println!("MEASURED added back after an undone Remove in {back:?}, waited out {}", waited.len());
}

/// ⌘Z of a Remove on such a drive: the torrent is added back with what it had, and nothing waits out a question. Its files
/// asked of at once took longer than the drive is waited for, each time, so it never came back.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_of_many_files_is_added_back_on_a_slow_drive() {
    let (back, waited) = added_back(FILES, SLOW, PATIENCE).await;
    assert!(back.is_some(), "never added back: {waited:?}");
    assert_eq!(waited, Vec::<String>::new(), "the engine waited for the drive");
}

/// How long till librqbit has a torrent of `count` files again after ⌘Z of its Remove, on a drive that takes `each` a
/// question, if it does within a minute and a half; and what the engine waited out meanwhile.
async fn added_back(count: usize, each: Duration, patience: Patience) -> (Option<Duration>, Vec<String>) {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, many_in(&downloads, count).await, true).await.unwrap().id;
    wait_for(&engine, id, Status::Done { reached: None }).await;
    settled(&engine).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let drive = drives::silence(&downloads, patience);
    drive.answers(true);
    drive.slow(each);
    let begun = std::time::Instant::now();
    let undone = tokio::spawn(engine.undo_later());
    let back = loop {
        if engine.inspect(move |a| a.torrents.get(&id).is_some_and(|t| t.lib.torrent().is_some())).await {
            break Some(begun.elapsed());
        }
        if begun.elapsed() > Duration::from_secs(90) {
            break None;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    let waited = drive.who_waited();
    drive.slow(Duration::ZERO);
    undone.await.unwrap().unwrap();
    engine.stop().await;
    (back, waited)
}

/// What a person does to a file.
#[derive(Clone, Copy, Debug)]
enum Does {
    Cuts,
    Edits,
    Replaces,
}

impl Does {
    fn to(self, path: &Path) {
        match self {
            Does::Cuts => std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(3).unwrap(),
            Does::Edits => {
                use crate::platform::fs::FileExt;
                std::fs::OpenOptions::new().write(true).open(path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
            }
            Does::Replaces => {
                let theirs = path.with_extension("theirs");
                std::fs::write(&theirs, [0xee; 2 * PIECE]).unwrap();
                std::fs::rename(&theirs, path).unwrap();
            }
        }
    }
}

/// A file cut, edited or replaced at a launch after its torrent's first look, before its files are opened: what the look saw
/// isn't trusted for it. Its torrent stops at Files don't match, and the file stays as the person left it (rules 1 and 2).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_changed_between_the_first_look_and_the_opening_is_found() {
    side_by_side(3, [Does::Cuts, Does::Edits, Does::Replaces], |does| async move {
        let dir = temp();
        let first = engine(dir.path()).await;
        let id = add(&first, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
        wait_for(&first, id, Status::Seeding).await;
        settled(&first).await;
        first.stop().await;

        let path = file(dir.path(), "a.bin");
        let left: Arc<std::sync::Mutex<Option<Vec<u8>>>> = Arc::default();
        let (leaves, changes) = (left.clone(), path.clone());
        // Run as the first slice of its files is about to be opened, which comes after the look.
        let init_in: super::super::files::InitIn = Arc::new(move |destination, init| {
            leaves.lock().unwrap().get_or_insert_with(|| {
                does.to(&changes);
                std::fs::read(&changes).unwrap()
            });
            super::super::files::init_in(destination, init)
        });
        let engine = engine_factory(dir.path(), Factory::new(init_in)).await;
        until(&engine, id, |s| *s == Status::FilesDontMatch).await;
        settled(&engine).await;
        assert_eq!(find(&engine, id).await.status, Status::FilesDontMatch, "{does:?}");
        let left = left.lock().unwrap().clone().expect("its files were opened");
        assert!(std::fs::read(&path).unwrap() == left, "{does:?}: as the person left it");
        engine.stop().await;
    })
    .await;
}

/// The drive stops answering as a torrent's files are opened to be compared: a command elsewhere is answered while it's
/// silent, and the torrent's edited file is found once it answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_hangs_as_a_torrent_is_added_back_holds_up_nothing_elsewhere() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent(dir.path()).await, false).await.unwrap().id;
    let other = add(&engine, &dir.path().join("other"), complete_torrent_in(dir.path(), "other", 7).await, false).await.unwrap().id;
    for id in [id, other] {
        wait_for(&engine, id, Status::Seeding).await;
    }
    settled(&engine).await;
    engine.command(id, TorrentCommand::Remove).await.unwrap();
    let path = file(dir.path(), "a.bin");
    Does::Edits.to(&path);
    let slices = Opens(engine.inspect(|a| a.hooks.before_slices.clone()).await);
    slices.0.hold(true);
    let undone = tokio::spawn(engine.undo_later());
    assert!(eventually(20, || slices.0.waiting()).await, "it's never added back");
    let drive = drives::silence(&downloads, Patience { wait: Duration::from_secs(30), unavailable_after: Duration::from_secs(120) });
    slices.0.hold(false);
    assert!(eventually(20, || drive.held() > 0).await, "nothing waits for the drive");
    let paused = tokio::time::timeout(Duration::from_secs(15), engine.command(other, TorrentCommand::Pause)).await;
    assert!(matches!(paused, Ok(Ok(()))), "a Pause elsewhere waited for the drive: {paused:?}, {:?}", drive.who_waited());
    assert!(drive.held() > 0, "answered only once the drive was");
    assert_eq!(drive.outside(), 0, "the engine asked the drive itself");
    drive.answers(true);
    undone.await.unwrap().unwrap();
    until(&engine, id, |s| *s == Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
    engine.stop().await;
}
