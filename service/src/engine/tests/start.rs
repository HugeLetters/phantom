//! Rule 10 of how Phantom treats your files: every start follows one rule, after a quit or a crash.
//! Each file's note keeps its size and modified time with what the torrent has; at a start a torrent
//! with a file that differs from its note is checked in full, and every other one resumes at once
//! from the pieces librqbit saved (ADR 0015).
//!
//! Full checks wait at a gate held through each start (`Factory::holding_full_checks`), while librqbit's
//! sampling of the pieces it saved never does: a torrent checked at the start is Checking until the
//! test opens it, and one that resumes never is.

use std::time::SystemTime;

use super::*;

/// What a test does with the regular tick: as usual, or (`Never`) none in the test's time, so what
/// the notes keep is what the test makes them.
#[derive(Clone, Copy)]
pub(super) enum Ticks {
    Usual,
    Never,
}

/// An engine in `dir` whose full checks wait at `gate` while it's held.
pub(super) async fn engine_at(dir: &Path, gate: &Arc<super::super::files::Gate>, ticks: Ticks) -> Engine {
    let size_check_every = match ticks {
        Ticks::Usual => SIZE_CHECK_EVERY,
        Ticks::Never => Duration::from_secs(3600),
    };
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), Default::default()),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto =
        Arc::new(|session, id, add, destination, factory| Box::pin(super::super::actor::add_into(session, id, add, destination, factory)));
    let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.join("data/session"));
    Engine::start_with(config, add_into, factory, super::super::Probes::real()).await.unwrap()
}

/// A torrent of three files of two pieces in `folder/pack`, its bytes its own (`by`): all of them
/// there, or (`downloading`) all but c.bin, which it then makes and downloads from no one.
async fn pack_in(folder: &Path, by: u8, downloading: bool) -> AddSource {
    let pack = folder.join("pack");
    std::fs::create_dir_all(&pack).unwrap();
    for (i, name) in ["a.bin", "b.bin", "c.bin"].iter().enumerate() {
        let bytes: Vec<u8> = (0..2 * PIECE).map(|n| (n * 7 + i * 31) as u8 ^ by).collect();
        std::fs::write(pack.join(name), bytes).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(PIECE as u32) };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&pack, options, &spawner).await.unwrap();
    if downloading {
        std::fs::remove_file(pack.join("c.bin")).unwrap();
    }
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// Sets the modified time of `path` to now, as librqbit writing into it does.
pub(super) fn written(path: &Path) {
    std::fs::OpenOptions::new().write(true).open(path).unwrap().set_modified(SystemTime::now()).unwrap();
}

/// A downloading torrent and a seeding one beside it, in `dir`: (downloading, seeding).
pub(super) async fn two(engine: &Engine, dir: &Path) -> (u64, u64) {
    let downloading = add_to(engine, pack_in(&dir.join("one"), 1, true).await, false, &dir.join("one")).await.unwrap().id;
    let seeding = add_to(engine, pack_in(&dir.join("two"), 2, false).await, false, &dir.join("two")).await.unwrap().id;
    wait_for(engine, downloading, Status::Downloading).await;
    wait_for(engine, seeding, Status::Seeding).await;
    (downloading, seeding)
}

/// The next start, its full checks held: each of `checked` is checked in full (Checking, held); each
/// of `resumed` resumes from its saved pieces at its status, added to librqbit once.
async fn started(dir: &Path, gate: &Arc<super::super::files::Gate>, checked: &[u64], resumed: &[(u64, Status)]) -> Engine {
    gate.hold(true);
    let engine = engine_at(dir, gate, Ticks::Usual).await;
    for &id in checked {
        wait_for(&engine, id, Status::Checking).await;
    }
    for (id, status) in resumed {
        sampled(&engine, *id).await;
        wait_for(&engine, *id, status.clone()).await;
    }
    settled(&engine).await;
    for &id in checked {
        assert_eq!(find(&engine, id).await.status, Status::Checking, "torrent {id}: checked in full, held");
    }
    for (id, status) in resumed {
        assert_eq!(find(&engine, *id).await.status, *status, "torrent {id}: resumed, no check");
        assert_eq!(librqbit_torrent(&engine, *id).await, 1, "torrent {id}: added once, with its saved pieces");
    }
    engine
}

/// A crash with a file written after its note: that torrent is checked in full at the start; the one
/// seeding beside it, untouched, resumes at once. Each ends as it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_checks_only_the_torrent_written_after_its_note() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Never).await;
    let (downloading, seeding) = two(&engine, dir).await;
    // librqbit writes into c.bin after the last time its note was kept, and the service dies.
    written(&dir.join("one/pack/c.bin"));
    engine.kill().await;

    let engine = started(dir, &gate, &[downloading], &[(seeding, Status::Seeding)]).await;
    gate.hold(false);
    wait_for(&engine, downloading, Status::Downloading).await;
    let had: Vec<Option<u64>> = files_on(&engine, downloading).await.iter().map(|f| f.1).collect();
    assert_eq!(had, [Some(FULL), Some(FULL), Some(0)], "what its check read");
    engine.stop().await;
}

/// A clean quit while a torrent downloads, and a start: it resumes at once, its pieces kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_mid_download_starts_at_once() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let (downloading, seeding) = two(&engine, dir).await;
    // Its last write just before the quit, after the regular tick kept its note.
    written(&dir.join("one/pack/c.bin"));
    engine.stop().await;

    let engine = started(dir, &gate, &[], &[(downloading, Status::Downloading), (seeding, Status::Seeding)]).await;
    let had: Vec<Option<u64>> = files_on(&engine, downloading).await.iter().map(|f| f.1).collect();
    assert_eq!(had, [Some(FULL), Some(FULL), Some(0)], "the pieces it saved");
    engine.stop().await;
}

/// On a file system with coarse times (two seconds, as FAT), a file written just before a quit can't
/// be told from one written after it in the same tick: the stop waits until it can, and the start
/// resumes at once, as on any other.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_on_a_coarse_file_system_waits_out_its_tick_and_starts_at_once() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let (downloading, seeding) = two(&engine, dir).await;
    engine.inspect(|a| a.coarse = Some(Duration::from_secs(2))).await;
    written(&dir.join("one/pack/c.bin"));
    engine.stop().await;

    let engine = started(dir, &gate, &[], &[(downloading, Status::Downloading), (seeding, Status::Seeding)]).await;
    engine.stop().await;
}

/// A crash right after a write on a file system with coarse times: the note was kept within the tick,
/// so its time isn't (a write in the same tick would leave it as it was), and the start checks it.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_within_a_coarse_tick_of_a_write_checks_the_torrent() {
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Never).await;
    let (downloading, seeding) = two(&engine, dir).await;
    written(&dir.join("one/pack/c.bin"));
    // The regular tick right after the write, on a coarse file system.
    let unsettled = engine
        .inspect(move |a| {
            a.coarse = Some(Duration::from_secs(2));
            a.refresh_notes(downloading, super::super::actor::Notes::All);
            a.save();
            super::super::notes::unsettled(&a.torrents[&downloading].record.notes).next().is_some()
        })
        .await;
    assert!(unsettled, "noted within its tick");
    engine.kill().await;

    let engine = started(dir, &gate, &[downloading], &[(seeding, Status::Seeding)]).await;
    engine.stop().await;
}

/// A file edited by the person while the torrent seeds: a clean quit doesn't take the edit for the
/// torrent's (only what librqbit may have written is noted anew), and the start checks it: Files don't
/// match, the edit untouched.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_while_it_seeds_is_checked_at_the_next_start() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let (_, seeding) = two(&engine, dir).await;
    let path = dir.join("two/pack/b.bin");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
    settled(&engine).await;
    engine.stop().await;

    let engine = started(dir, &gate, &[seeding], &[]).await;
    gate.hold(false);
    wait_for(&engine, seeding, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
    engine.stop().await;
}

/// A Delete undone, then a file of the torrent edited by the person and a quit: adding it back isn't
/// librqbit writing into that file, so the quit doesn't take the edit for the torrent's, and the start
/// checks it: Files don't match, the edit untouched (rule 10, #859).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_edited_after_an_undone_delete_is_checked_at_the_next_start() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let (_, seeding) = two(&engine, dir).await;
    engine.command(seeding, TorrentCommand::Delete).await.unwrap();
    engine.undo().await.unwrap();
    wait_for(&engine, seeding, Status::Seeding).await;
    let path = dir.join("two/pack/b.bin");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
    settled(&engine).await;
    engine.stop().await;

    let engine = started(dir, &gate, &[seeding], &[]).await;
    gate.hold(false);
    wait_for(&engine, seeding, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
    engine.stop().await;
}

/// A file a downloading torrent has whole, edited by the person while it gets another, then a quit:
/// librqbit writes only into the file it doesn't have whole, so only that one's note is kept anew
/// (file by file, #859): a.bin's still differs. The start checks it: Files don't match, the edit
/// untouched.
#[tokio::test(flavor = "multi_thread")]
async fn a_whole_file_of_a_downloading_torrent_edited_is_checked_at_the_next_start() {
    use crate::platform::fs::FileExt;
    let dir = temp();
    let dir = dir.path();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_at(dir, &gate, Ticks::Usual).await;
    let (downloading, _) = two(&engine, dir).await;
    let path = dir.join("one/pack/a.bin");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], PIECE as u64).unwrap();
    settled(&engine).await;
    // What the stop keeps anew, judged as it judges it: the file librqbit gets and doesn't have whole,
    // not a.bin. Read here, as the restart alone can't tell: librqbit's sample of the pieces it saved
    // sometimes reads the edited piece, and checks in full by itself.
    let differs = engine
        .inspect(move |a| {
            let wrote = a.torrents[&downloading].written();
            a.refresh_notes(downloading, super::super::actor::Notes::Of(wrote.files));
            let record = &a.torrents[&downloading].record;
            super::super::notes::start_checks(&record.notes, &record.normal(), super::super::notes::at_paths(&record.paths()))
        })
        .await;
    assert!(differs, "a.bin's note keeps it as it was before the edit");
    engine.stop().await;

    let engine = started(dir, &gate, &[downloading], &[]).await;
    gate.hold(false);
    wait_for(&engine, downloading, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&path).unwrap()[PIECE..], [0xee; PIECE], "the person's edit");
    engine.stop().await;
}

/// How a run ends before the torrent goes on downloading.
#[derive(Clone, Copy, Debug)]
enum Then {
    Quit,
    Crash,
    PauseAndResume,
}

/// Phantom writes into a file it's still downloading, so it takes a person's edit of one for its own: after a quit, a
/// crash that comes after a look at the file, or a Pause and a Resume, nothing checks it, and the download goes over an
/// edit of a part it didn't have yet (ADR 0015, #1568). Full checks are held, so a torrent that finishes had none.
#[tokio::test(flavor = "multi_thread")]
async fn an_edit_of_a_part_still_to_download_is_downloaded_over() {
    side_by_side(3, [Then::Quit, Then::Crash, Then::PauseAndResume], |then| async move {
        use crate::platform::fs::FileExt;
        let dir = temp();
        let dir = dir.path();
        let whole: Vec<u8> = (0..4 * PIECE).map(|n| (n * 7 + n / PIECE) as u8).collect();
        let seeded = dir.join("seed/pack");
        std::fs::create_dir_all(&seeded).unwrap();
        std::fs::write(seeded.join("a.bin"), &whole).unwrap();
        let (seeder, torrent, hash, _) = seed(dir, &seeded, PIECE as u32).await;
        let seeding = seeder.get(librqbit::api::TorrentIdOrHash::parse(&hash).unwrap()).unwrap();
        seeding.wait_until_initialized().await.unwrap();
        seeder.pause(&seeding).await.unwrap();

        // Half of it is had, and nobody gives the rest yet.
        let folder = dir.join("one");
        let path = folder.join("pack/a.bin");
        std::fs::create_dir_all(folder.join("pack")).unwrap();
        std::fs::write(&path, [&whole[..2 * PIECE], &[0; 2 * PIECE]].concat()).unwrap();
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        let mut engine = engine_at(dir, &gate, Ticks::Usual).await;
        let id = add_to(&engine, AddSource::TorrentFile(torrent), false, &folder).await.unwrap().id;
        wait_for(&engine, id, Status::Downloading).await;
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().write_all_at(&[0xee; PIECE], 3 * PIECE as u64).unwrap();
        settled(&engine).await;

        gate.hold(true);
        match then {
            Then::Quit => engine.stop().await,
            Then::Crash => engine.kill().await,
            Then::PauseAndResume => engine.command(id, TorrentCommand::Pause).await.unwrap(),
        }
        assert_eq!(std::fs::read(&path).unwrap()[3 * PIECE..], [0xee; PIECE], "{then:?}: the edit is there till the download gets to it");
        seeder.unpause(&seeding).await.unwrap();
        match then {
            Then::Quit | Then::Crash => engine = engine_at(dir, &gate, Ticks::Usual).await,
            Then::PauseAndResume => engine.command(id, TorrentCommand::Resume).await.unwrap(),
        }
        wait_for(&engine, id, Status::Seeding).await;
        assert!(std::fs::read(&path).unwrap() == whole, "{then:?}: downloaded over the edit");
        engine.stop().await;
    })
    .await;
}
