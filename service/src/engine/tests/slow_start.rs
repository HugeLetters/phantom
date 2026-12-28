//! #1407, part 2: a torrent's files are opened, granted and looked at off the actor, however many there are. A drive
//! that answers slowly holds up only the torrent that starts, and one that doesn't answer only its own.

use super::super::drives::{self, Patience, Silence};
use super::super::files::{At, Factory};
use super::*;

const FILES: usize = 60;
/// At [`SLOW`] each, one question for each of so many files takes longer than the drive is waited for ([`SHORT`]). Few
/// and long: a sleep takes some 60 ms more on GitHub's macOS runner.
const SLOW_FILES: usize = 7;
const SLOW: Duration = Duration::from_millis(100);
const SHORT: Patience = Patience { wait: Duration::from_millis(500), ..PATIENCE };
/// How long a slice is there: well within that.
const SLICE: Duration = Duration::from_millis(200);
const PATIENCE: Patience = Patience { wait: Duration::from_secs(1), unavailable_after: Duration::from_secs(60) };

fn many(count: usize) -> AddSource {
    let names: Vec<String> = (0..count).map(|n| format!("f{n}")).collect();
    multi_file_torrent(&names.iter().map(String::as_str).collect::<Vec<_>>())
}

/// A paused torrent of `count` files, none made yet, on a drive that answers at once for now, and one that seeds elsewhere.
struct Paused {
    engine: Engine,
    id: u64,
    elsewhere: u64,
    downloads: PathBuf,
    drive: Silence,
}

async fn paused(dir: &Path, count: usize, patience: Patience, factory: Factory) -> Paused {
    let engine = engine_factory(dir, factory).await;
    let downloads = dir.join("downloads");
    let elsewhere = add(&engine, &dir.join("other"), complete_torrent_in(dir, "other", 7).await, false).await.unwrap().id;
    wait_for(&engine, elsewhere, Status::Seeding).await;
    let id = add(&engine, &downloads, many(count), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    settled(&engine).await;
    let drive = drives::silence(&downloads, patience);
    drive.answers(true);
    Paused { engine, id, elsewhere, downloads, drive }
}

fn plain() -> Factory {
    Factory::new(Arc::new(super::super::files::init_in))
}

async fn started(engine: &Engine, id: u64, times: usize) {
    until_actor(engine, "it starts", move |a| a.torrents[&id].started >= times as _).await;
}

/// Every question takes a while: a torrent of many files starts, first with none of them made, then with every one
/// noted, and the engine waits out no question meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_of_many_files_starts_on_a_slow_drive_and_the_engine_waits_for_none_of_it() {
    let dir = temp();
    let Paused { engine, id, drive, .. } = paused(dir.path(), SLOW_FILES, SHORT, plain()).await;
    engine.inspect(|a| a.hooks.slice = Some(SLICE)).await;
    drive.slow(SLOW);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    started(&engine, id, 1).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    started(&engine, id, 2).await;
    assert_eq!(drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    engine.stop().await;
}

/// The drive stops answering as a torrent's files are granted: a Pause and a Remove there, and what's elsewhere, are
/// answered while it's silent, and so is a Quit.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_stops_answering_as_files_are_granted_holds_up_no_pause_remove_or_quit() {
    side_by_side(3, 0..3, |n: usize| async move {
        let dir = temp();
        let patience = Patience { wait: Duration::from_secs(30), unavailable_after: Duration::from_secs(120) };
        let Paused { engine, id, elsewhere, drive, .. } = paused(dir.path(), FILES, patience, plain()).await;
        drive.slow(Duration::from_millis(5));
        let from = drive.looks();
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        // Past the Resume's own look, at a file being granted.
        assert!(eventually(20, || drive.looks() >= from + FILES + 5).await, "never granted");
        drive.answers(false);
        assert!(eventually(20, || drive.held() > 0).await, "nothing waits for the drive");
        let who = || drive.who_waited();
        let within = |what: &'static str| move |_: tokio::time::error::Elapsed| panic!("{what} waited for the drive: {:?}", who());
        let soon = Duration::from_secs(15);
        tokio::time::timeout(soon, engine.command(elsewhere, TorrentCommand::Pause))
            .await
            .unwrap_or_else(within("a Pause elsewhere"))
            .unwrap();
        match n {
            0 => tokio::time::timeout(soon, engine.command(id, TorrentCommand::Pause)).await.unwrap_or_else(within("its Pause")).unwrap(),
            1 => tokio::time::timeout(soon, engine.command(id, TorrentCommand::Remove)).await.unwrap_or_else(within("its Remove")).unwrap(),
            _ => {}
        }
        assert!(drive.held() > 0, "answered only once the drive was");
        drive.answers(true);
        engine.stop().await;
    })
    .await;
}

/// A file cut by a person, just before it's opened, to less than Phantom had of it, is never lengthened nor written
/// into: its torrent's files don't match (rule 2). No look before the start saw it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_just_before_its_opened_is_never_lengthened() {
    let dir = temp();
    let cut: Arc<std::sync::Mutex<Option<PathBuf>>> = Arc::default();
    let cuts = cut.clone();
    let hook: super::super::storage::Hook = Arc::new(move |now| {
        if now == At::Granting
            && let Some(path) = cuts.lock().unwrap().take()
        {
            std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(3).unwrap();
        }
    });
    let engine = engine_factory(dir.path(), plain().with_hook(hook)).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    settled(&engine).await;
    let path = engine.inspect(move |a| a.torrents[&id].record.paths()[0].clone()).await;
    let was = engine.inspect(move |a| a.torrents[&id].started).await;
    *cut.lock().unwrap() = Some(path.clone());
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 3, "as the person left it");
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, was, "it never ran");
    engine.stop().await;
}

/// A person cuts a file a slice of the grant opened already, as the next is about to be: the look at the end finds it,
/// so librqbit never writes into it.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_cut_after_its_slice_opened_it_is_never_written() {
    let dir = temp();
    // The file to cut, once armed, and how many were granted since.
    let cut: Arc<std::sync::Mutex<Option<(PathBuf, usize)>>> = Arc::default();
    let cuts = cut.clone();
    let hook: super::super::storage::Hook = Arc::new(move |now| {
        if now == At::Granting
            && let Some((path, granting)) = &mut *cuts.lock().unwrap()
        {
            *granting += 1;
            if *granting == 2 {
                std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(3).unwrap();
            }
        }
    });
    let engine = engine_factory(dir.path(), plain().with_hook(hook)).await;
    let id = add(&engine, &dir.path().join("downloads"), complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    settled(&engine).await;
    let (path, was) = engine
        .inspect(move |a| {
            a.hooks.slice = Some(Duration::ZERO);
            (a.torrents[&id].record.paths()[0].clone(), a.torrents[&id].started)
        })
        .await;
    *cut.lock().unwrap() = Some((path.clone(), 0));
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 3, "as the person left it");
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, was, "it never ran");
    engine.stop().await;
}

/// The drive is silent as Phantom quits, its slice at a file: the quit waits for it once, not for each file.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_waits_for_a_silent_drive_once() {
    let dir = temp();
    let Paused { engine, id, drive, .. } = paused(dir.path(), FILES, PATIENCE, plain()).await;
    drive.slow(Duration::from_millis(5));
    let from = drive.looks();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    assert!(eventually(20, || drive.looks() >= from + FILES + 5).await, "never granted");
    drive.answers(false);
    assert!(eventually(20, || drive.held() > 0).await, "nothing waits for the drive");
    let waited = tokio::time::timeout(Duration::from_secs(10), engine.stop()).await;
    let held = drive.held();
    drive.answers(true);
    assert!(waited.is_ok(), "the quit waited for the drive: {:?}", drive.who_waited());
    assert!(held > 0, "quit only once the drive answered");
}

/// Several torrents of many files start at once on a slow drive: their slices take turns behind what else is asked
/// of it, so it's never taken for one that doesn't answer.
#[tokio::test(flavor = "multi_thread")]
async fn many_big_torrents_starting_at_once_dont_make_a_slow_drive_silent() {
    let dir = temp();
    // Two slices each. A question waits for one; behind one of each torrent's it would wait for longer than this.
    const EACH: usize = 4;
    let patience = Patience { wait: Duration::from_millis(800), ..PATIENCE };
    let Paused { engine, id, downloads, drive, .. } = paused(dir.path(), EACH, patience, plain()).await;
    engine.inspect(|a| a.hooks.slice = Some(SLICE)).await;
    let mut ids = vec![id];
    for torrent in 0..4 {
        let names: Vec<String> = (0..EACH).map(|n| format!("t{torrent}-{n}")).collect();
        let source = multi_file_torrent(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let id = add(&engine, &downloads, source, true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        ids.push(id);
    }
    settled(&engine).await;
    drive.slow(SLOW);
    // All at once: none waits for the one before to be answered.
    let resumed: Vec<_> = ids.iter().map(|id| tokio::spawn(engine.command_later(*id, TorrentCommand::Resume))).collect();
    let all_started = async {
        for id in ids {
            started(&engine, id, 1).await;
        }
        for resumed in resumed {
            resumed.await.unwrap().unwrap();
        }
    };
    let asks = async {
        loop {
            let at = downloads.clone();
            let answer = tokio::task::spawn_blocking(move || drives::ask(&at, || ()).is_ok()).await.unwrap();
            assert!(answer, "a question waited for more than a slice");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        () = all_started => {}
        () = asks => {}
    }
    assert_eq!(drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    engine.stop().await;
}

/// How long a torrent of `FILES` (1500) files takes to start on a drive that takes `EACH_MS` (4) a question, and how
/// long a Pause or Resume elsewhere waits meanwhile. By hand: `--run-ignored only -E 'test(/a_slow_start_measured/)'`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn a_slow_start_measured() {
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (files, each) = (env("FILES", 1500) as usize, Duration::from_millis(env("EACH_MS", 4)));
    let dir = temp();
    let Paused { engine, id, elsewhere, drive, downloads } = paused(dir.path(), files, drives::PATIENCE, plain()).await;
    let engine = Arc::new(engine);
    for run in ["none made", "all made"] {
        drive.slow(each);
        let was = engine.inspect(move |a| a.torrents[&id].started).await;
        let begun = std::time::Instant::now();
        let resumed = tokio::spawn(engine.command_later(id, TorrentCommand::Resume));
        let (mut waits, mut flip) = (Vec::new(), true);
        let started = loop {
            let asked = std::time::Instant::now();
            let command = if flip { TorrentCommand::Pause } else { TorrentCommand::Resume };
            flip = !flip;
            engine.command(elsewhere, command).await.unwrap();
            waits.push(asked.elapsed());
            if engine.inspect(move |a| a.torrents[&id].started).await > was {
                break true;
            }
            if begun.elapsed() > Duration::from_secs(150) {
                break false;
            }
        };
        let took = begun.elapsed();
        waits.sort();
        println!(
            "MEASURED {run}: files={files} each={each:?} started={started} in {took:?}; elsewhere {:?} at most, {:?} in the middle, of {}; waited out {:?}",
            waits.last().unwrap(),
            waits[waits.len() / 2],
            waits.len(),
            drive.who_waited().len()
        );
        drive.slow(Duration::ZERO);
        resumed.abort();
        if !started {
            break;
        }
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        settled(&engine).await;
    }
    let _ = downloads;
    engine.stop().await;
}
