//! Letting go of a file set Off and gone from its path (rule 6): one a Move to Trash took, or one
//! deleted or moved away by hand (#276). Its torrent is taken out of librqbit and added back without
//! its pieces, its row as it was. Every Trash here is the test's own folder.

use std::sync::atomic::{AtomicBool, Ordering};

use super::super::actor::letgo::CrashAt;
use super::super::machine::librqbit::Lib;
use super::super::storage::open_on;
use super::*;

/// The item the test's Trash holds of the file named `name`.
fn in_trash(dir: &Path, name: &str) -> PathBuf {
    let items = std::fs::read_dir(dir.join("trash")).unwrap().flatten();
    let items: Vec<PathBuf> = items.map(|e| e.path()).collect();
    items
        .iter()
        .find(|p| p.to_string_lossy().ends_with(&format!("%{name}")))
        .cloned()
        .unwrap_or_else(|| panic!("{name} not in the trash: {items:?}"))
}

/// The name of torrent `id`'s file `index`: librqbit orders them its own way.
async fn name(engine: &Engine, id: u64, index: usize) -> String {
    engine.details(id).await.unwrap().files[index].path.file_name().unwrap().to_string_lossy().into_owned()
}

/// How many pieces librqbit has saved of torrent `hash`.
pub(super) fn saved_pieces(dir: &Path, hash: &str) -> u64 {
    super::super::bitv::pieces(&std::fs::read(super::super::bitv::path(&dir.join("data/session"), hash)).unwrap_or_default())
}

/// Whether the engine is done letting go of torrent `id`'s files: nothing to let go of, no let-go
/// under way in its record, and librqbit has it, past resuming.
pub(super) async fn let_go(engine: &Engine, id: u64) -> bool {
    engine
        .inspect(move |a| {
            let Some(t) = a.torrents.get(&id) else { return false };
            !t.record.phase.letting_go()
                && matches!(t.lib, Lib::In(_))
                && a.off_gone(id).is_empty()
                && !a.off_takes_out(id)
                && !a.reading_off(id)
        })
        .await
}

/// [`engine`]'s, counting into `reads` every read librqbit makes of the torrents' files.
pub(super) async fn engine_counting(dir: &Path, reads: Arc<std::sync::atomic::AtomicUsize>) -> Engine {
    engine_reading(dir, reads, Arc::default()).await
}

/// [`engine_counting`]'s, each read waiting while `gate` is held.
async fn engine_reading(dir: &Path, reads: Arc<std::sync::atomic::AtomicUsize>, gate: Arc<super::super::files::Gate>) -> Engine {
    let factory = super::super::files::Factory::default().counting_reads(reads).with_gate(super::super::files::At::Read, gate);
    engine_factory(dir, factory, Default::default()).await
}

/// [`engine`]'s, librqbit's storage through `factory`, its trash waiting while `trash` is held.
pub(super) async fn engine_factory(dir: &Path, factory: super::super::files::Factory, trash: super::super::trash::Gate) -> Engine {
    let config = Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("downloads"),
        listen_port: 0,
        upnp: false,
        offline: true,
        size_check_every: SIZE_CHECK_EVERY,
        poll_every: super::super::POLL_EVERY,
        trash: super::super::trash::into(dir.join("trash"), Default::default(), trash),
        speed_limits: Default::default(),
        seeding: Default::default(),
    };
    let add_into: super::super::actor::AddInto =
        Arc::new(|session, id, add, destination, factory| Box::pin(super::super::actor::add_into(session, id, add, destination, factory)));
    Engine::start_with(config, add_into, factory, super::super::Probes::real()).await.unwrap()
}

/// librqbit's torrent for torrent `id` now, as how many times the actor added it, if librqbit has it:
/// another once it's taken out and added again.
async fn librqbit_handle(engine: &Engine, id: u64) -> Option<u32> {
    engine.inspect(move |a| a.torrents.get(&id).filter(|t| t.lib.torrent().is_some()).map(|t| t.added)).await
}

/// What librqbit has of each file of torrent `id`, as its details say.
async fn progress(engine: &Engine, id: u64) -> Vec<u64> {
    engine.details(id).await.unwrap().files.iter().map(|f| f.progress_bytes.unwrap_or(0)).collect()
}

/// Waits up to 10 seconds for torrent `id` to have let go of its file `file`:
/// listed, nothing left to let go of, and none of the file had.
pub(super) async fn until_let_go(engine: &Engine, id: u64, file: usize) {
    for _ in 0..1000 {
        let listed = engine.listing().await.iter().any(|t| t.id == id);
        if listed && let_go(engine, id).await && progress(engine, id).await[file] == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("torrent {id} never let go: {:?}", progress(engine, id).await);
}

/// An engine in `dir` with a torrent Seeding, whose first file a Move to Trash took, killed at `at` as
/// it lets go of it: the torrent's id and info hash.
pub(super) async fn crashed_letting_go(dir: &Path, at: CrashAt) -> (u64, String) {
    let engine = engine(dir).await;
    let source = valid_pack(dir).await;
    let id = add(&engine, &dir.join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    let crashed = Arc::new(AtomicBool::new(false));
    let flag = crashed.clone();
    engine.inspect(move |a| a.hooks.crash_letting_go = Some((at, flag))).await;
    // Answered or not: the crash comes before its step ends.
    let _trashing = engine.sent(id, TorrentCommand::TrashFiles { files: vec![0] }).await;
    for _ in 0..1000 {
        if crashed.load(Ordering::SeqCst) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(crashed.load(Ordering::SeqCst), "{at:?}: killed there");
    // Till it's gone, the records closed: the next start opens them.
    engine.kill().await;
    (id, hash)
}

/// Rule 6: a crash cuts the let-go short once its flag is saved, once the torrent is out of librqbit,
/// or once it's back but the flag isn't cleared yet. The next start checks it in full (held here at
/// the full checks' gate: Checking), clears the flag, and it seeds again with the other file only:
/// the file in the Trash isn't offered, and nothing is left kept aside.
#[tokio::test(flavor = "multi_thread")]
async fn a_let_go_a_crash_cuts_short_is_checked_at_the_next_start() {
    side_by_side(3, [CrashAt::Flagged, CrashAt::TakenOut, CrashAt::AddedBack], |at| async move {
        let dir = temp();
        let (id, hash) = crashed_letting_go(dir.path(), at).await;
        let data = dir.path().join("data");
        let flagged = super::super::store::Store::load(&data, &data.join("session")).unwrap().records;
        assert!(flagged.iter().any(|r| r.id == id && r.phase.letting_go()), "{at:?}: the flag is saved");
        let gate = Arc::new(super::super::files::Gate::default());
        let _opens = Opens(gate.clone());
        gate.hold(true);
        let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.path().join("data/session"));
        let engine = engine_factory(dir.path(), factory, Default::default()).await;
        wait_for(&engine, id, Status::Checking).await;
        let flag = engine.inspect(move |a| a.torrents[&id].record.phase.letting_go()).await;
        assert!(!flag, "{at:?}: cleared as it starts");
        gate.hold(false);
        until(&engine, id, |s| *s == Status::Seeding).await;
        assert_eq!(librqbit_progress(&engine, id).await, [0, 65536], "{at:?}: none of the file in the Trash had");
        assert_eq!(progress(&engine, id).await, [0, 65536], "{at:?}");
        assert_eq!(saved_pieces(dir.path(), &hash), 4, "{at:?}: the other file's only");
        let stashes = std::fs::read_dir(dir.path().join("data/undo")).map_or(0, |d| d.flatten().filter(|e| e.path().is_dir()).count());
        assert_eq!(stashes, 0, "{at:?}: nothing kept aside any more");
        engine.stop().await;
    })
    .await;
}

/// Rule 6: a let-go that ran to its end, then a crash: the next start resumes the torrent at once
/// from what librqbit saved, which has none of the file's pieces, and offers none of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_crash_after_a_let_go_starts_at_once_without_the_file() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    until_let_go(&engine, id, 0).await;
    engine.kill().await;
    drop(engine);
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    gate.hold(true);
    let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.path().join("data/session"));
    let engine = engine_factory(dir.path(), factory, Default::default()).await;
    until(&engine, id, |s| *s == Status::Seeding).await;
    until_let_go(&engine, id, 0).await;
    assert_eq!(librqbit_handle(&engine, id).await, Some(1), "added once, with its saved pieces: no check");
    assert_eq!(librqbit_progress(&engine, id).await, [0, 65536]);
    assert_eq!(saved_pieces(dir.path(), &hash), 4);
    engine.stop().await;
}

/// Rule 6: a let-go whose pieces can't be put back once the torrent is out (a test's fault) adds it
/// back to check in full, not as an error: it seeds the other file, and none of the gone one.
#[tokio::test(flavor = "multi_thread")]
async fn a_let_go_that_cant_put_back_the_pieces_checks_the_torrent() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.inspect(|a| a.hooks.fail_letting_go = true).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    until_let_go(&engine, id, 0).await;
    until(&engine, id, |s| *s == Status::Seeding).await;
    assert_eq!(librqbit_progress(&engine, id).await, [0, 65536]);
    assert!(!engine.inspect(|a| a.hooks.fail_letting_go).await, "the fault was met");
    engine.stop().await;
}

/// S1 of #223 still holds once a file is let go of: the torrent's peers drop once, as it's taken out
/// of librqbit, connect again, and get the rest. Here the engine seeds, and finds a slow leecher
/// through a tracker that names it, again as it's added back and started; the leecher is part way
/// when one file is moved to the Trash (ADR 0014: it stops seeding it at once), and gets every byte
/// of the other file. Were the file only closed, the leecher's next request for one of its pieces
/// would drop it (#223's probe: nothing more).
#[tokio::test(flavor = "multi_thread")]
async fn peers_connect_again_once_a_file_moved_to_the_trash_is_let_go_of_and_get_the_rest() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerOptions, SessionOptions};
    let dir = temp();
    let leecher = librqbit::Session::new_with_opts(
        dir.path().join("leecher-session"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ratelimits: librqbit::limits::LimitsConfig { download_bps: std::num::NonZeroU32::new(256 << 10), upload_bps: None },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let announce = tracker(leecher.listen_addr().expect("the leecher listens").port());
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let size = 512 * 1024;
    for (name, byte) in [("a.bin", 3u8), ("b.bin", 5)] {
        std::fs::write(pack.join(name), (0..size).map(|n| (n % 241) as u8 ^ byte).collect::<Vec<u8>>()).unwrap();
    }
    let options = CreateTorrentOptions { name: None, trackers: vec![announce], piece_length: Some(16384) };
    let created = librqbit::create_torrent(&pack, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
    let bytes = created.as_bytes().unwrap().to_vec();
    let leech = dir.path().join("leech");
    std::fs::create_dir_all(&leech).unwrap();
    let opts = AddTorrentOptions { output_folder: Some(leech.to_str().unwrap().to_owned()), ..Default::default() };
    let Ok(AddTorrentResponse::Added(_, leeching)) = leecher.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(opts)).await else {
        panic!("added")
    };
    let engine = engine(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(bytes), true).await.unwrap().id;
    wait_for(&engine, id, Status::Done { reached: None }).await;
    let second = name(&engine, id, 1).await;
    let first = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    // Part way: it's getting both files from the engine.
    for _ in 0..1000 {
        if leeching.stats().progress_bytes >= 128 * 1024 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let part = leeching.stats().progress_bytes;
    assert!((128 * 1024..2 * size as u64).contains(&part), "part way: {part}");
    let open = open_on(&first);
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    // Let go of, as far as the engine goes: closed, nothing left in its record. What follows is the
    // peer's.
    let holding = || let_go(&engine, id);
    for _ in 0..1000 {
        if open() == 0 && holding().await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(open() == 0 && holding().await, "let go of");
    let whole = |s: &librqbit::TorrentStats| s.file_progress.get(1) == Some(&(size as u64));
    for _ in 0..3000 {
        if whole(&leeching.stats()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(whole(&leeching.stats()), "the peer got the rest: {:?}", leeching.stats());
    assert_eq!(std::fs::read(leech.join(&second)).unwrap(), std::fs::read(pack.join(&second)).unwrap());
    // And stays, through what the engine does by itself: nothing it asks for drops it again.
    for _ in 0..2 {
        tokio::join!(polls(&engine, 1), size_checks(&engine, 1));
        let live = leeching.stats().live.map_or(0, |l| l.snapshot.peer_stats.live);
        assert_eq!(live, 1, "connected: {:?}", leeching.stats());
    }
    engine.stop().await;
    leecher.stop().await;
}

/// Rule 6: a file set Off and deleted by hand while a step runs on its torrent's lane (a Move to Trash
/// of the other file, held as it moves) isn't let go of then: nothing is recorded, and the torrent
/// stays in librqbit through the size checks. The step lets go of both before it ends, and is
/// answered once that's over.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_gone_while_a_step_runs_on_its_lane_is_let_go_of_as_the_step_ends() {
    let dir = temp();
    let trash = super::super::trash::Gate::default();
    let _opens = OpensTrash(trash.clone());
    let engine = engine_factory(dir.path(), super::super::files::Factory::default(), trash.clone()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
    let before = librqbit_handle(&engine, id).await;
    super::super::trash::hold(&trash, true);
    let moving = engine.sent(id, TorrentCommand::TrashFiles { files: vec![1] }).await;
    held_at_the_gate(&trash).await;
    std::fs::remove_file(dir.path().join("downloads/pack").join(name(&engine, id, 0).await)).unwrap();
    for _ in 0..3 {
        size_checks(&engine, 1).await;
        assert_eq!(librqbit_handle(&engine, id).await, before, "not taken out of librqbit while a step runs on its lane");
        assert!(!engine.inspect(move |a| a.torrents[&id].record.phase.letting_go()).await, "nothing recorded");
    }
    assert_eq!(progress(&engine, id).await[0], 0, "shown none of it at once");
    super::super::trash::hold(&trash, false);
    moving.await.unwrap();
    assert_ne!(librqbit_handle(&engine, id).await, before, "taken out and added back before the step's answer");
    until_let_go(&engine, id, 0).await;
    assert_eq!(librqbit_progress(&engine, id).await, [0, 0], "neither had");
    engine.stop().await;
}

/// Rule 6, #773 `be22d24f`: a torrent let run while a Move to Trash of a file it has pieces of is under
/// way doesn't start, nor make its other files, till the Move to Trash ends and lets go of that file.
/// Its check is over but not noted yet as the file is set Off, and the trash is held before it takes
/// it: noted then, nothing at the path says the file went, yet it's going.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_doesnt_start_till_a_move_to_trash_under_way_lets_go_of_its_file() {
    let dir = temp();
    let trash = super::super::trash::Gate::default();
    let _opens = OpensTrash(trash.clone());
    let engine = engine_factory(dir.path(), super::super::files::Factory::default(), trash.clone()).await;
    let source = valid_pack(dir.path()).await;
    let made = file(dir.path(), "b.bin");
    std::fs::remove_file(&made).unwrap();
    engine.inspect(|a| a.hooks.noting_held = true).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    for _ in 0..1000 {
        if engine.inspect(move |a| a.check_over_unnoted(id)).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(engine.inspect(move |a| a.check_over_unnoted(id)).await, "librqbit's check never ended");
    let a = index_of(&engine, id, "a.bin").await;
    super::super::trash::hold_before(&trash, &dir.path().join("downloads/pack"));
    let moving = engine.sent(id, TorrentCommand::TrashFiles { files: vec![a] }).await;
    held_at_the_gate(&trash).await;
    let (noted, was_noted) = std::sync::mpsc::channel();
    engine.inspect(move |actor| actor.release_noting(id, move || noted.send(()).unwrap())).await;
    tokio::task::spawn_blocking(move || was_noted.recv_timeout(Duration::from_secs(10))).await.unwrap().expect("noted");
    size_checks(&engine, 2).await;
    assert_eq!(engine.inspect(move |actor| actor.torrents[&id].started).await, 0, "not started while its Move to Trash runs");
    assert!(!made.exists(), "b.bin not made while the Move to Trash runs");
    super::super::trash::hold(&trash, false);
    moving.await.unwrap();
    until_let_go(&engine, id, a).await;
    for _ in 0..1000 {
        if made.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(made.exists(), "b.bin made once the Move to Trash let go of a.bin");
    until_actor(&engine, "started then", move |actor| actor.torrents[&id].started >= 1).await;
    engine.stop().await;
}

/// What ends the wait of [`a_check_whose_result_is_unread_holds_a_let_go_and_nothing_else`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum Ends {
    Read,
    /// librqbit's end of the check is never told: a poll finds it.
    Untold,
    Pause,
    Check,
    TrashFiles,
    Remove,
    DriveGone,
    Quit,
}

/// Rule 6, #773 `a59fea1f`: while what a check found isn't read, an Off file that's gone isn't let go of. Only that waits: a
/// Pause, a Check, a Move to Trash, a Remove, its drive going and a quit go through meanwhile, and once the result is
/// read (told, or found by a poll) the file is let go of.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_whose_result_is_unread_holds_a_let_go_and_nothing_else() {
    use Ends::*;
    side_by_side(4, [Read, Untold, Pause, Check, TrashFiles, Remove, DriveGone, Quit], |ends| async move {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let source = valid_pack(dir.path()).await;
        engine.inspect(|a| a.hooks.noting_held = true).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        until_actor(&engine, "the check is over", move |a| a.check_over_unnoted(id)).await;
        let (a, b) = (index_of(&engine, id, "a.bin").await, index_of(&engine, id, "b.bin").await);
        engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Off }).await.unwrap();
        let before = librqbit_handle(&engine, id).await;
        std::fs::remove_file(file(dir.path(), "a.bin")).unwrap();
        size_checks(&engine, 3).await;
        assert_eq!(librqbit_handle(&engine, id).await, before, "{ends:?}: not let go of while the result is unread");
        assert!(engine.inspect(move |actor| actor.torrents[&id].record.stubs.is_empty()).await, "{ends:?}: no stub");

        let asked = |command| {
            let engine = &engine;
            async move {
                let answer = tokio::time::timeout(Duration::from_secs(10), engine.command(id, command)).await;
                answer.unwrap_or_else(|_| panic!("{ends:?} waits for the result")).unwrap();
            }
        };
        let downloads = dir.path().join("downloads");
        match ends {
            Read | Untold => {}
            Pause => asked(TorrentCommand::Pause).await,
            Check => asked(TorrentCommand::Check).await,
            TrashFiles => asked(TorrentCommand::TrashFiles { files: vec![b] }).await,
            Remove => {
                asked(TorrentCommand::Remove).await;
                return engine.stop().await;
            }
            DriveGone => {
                let away = dir.path().join("away");
                std::fs::rename(&downloads, &away).unwrap();
                until(&engine, id, |s| matches!(s, Status::DestinationUnavailable { .. })).await;
                std::fs::rename(&away, &downloads).unwrap();
                until(&engine, id, |s| !matches!(s, Status::DestinationUnavailable { .. })).await;
            }
            Quit => {
                tokio::time::timeout(Duration::from_secs(10), engine.stop()).await.expect("a quit waits for the result");
                let engine = super::engine(dir.path()).await;
                until_let_go(&engine, id, a).await;
                return engine.stop().await;
            }
        }
        match ends {
            Untold => engine.inspect(|actor| actor.hooks.noting_held = false).await,
            _ => engine.inspect(move |actor| actor.release_noting(id, || ())).await,
        }
        until_actor(&engine, "the file is let go of", move |actor| actor.torrents[&id].record.stubs.contains(&a)).await;
        until_let_go(&engine, id, a).await;
        engine.stop().await;
    })
    .await;
}

/// R2 of the review of #242: a let-go of a torrent whose other file, set Off, was cut short by hand
/// meanwhile (one deleted is let go of too, #276). Before #910, librqbit's sample of the pieces it was
/// handed failed on that file and it checked in full. Now that file's pieces are checked again as it's
/// added back (rule 10): none hash, none is handed over, and there's no check in full (held here: it
/// would wait). Rule 6 reads that file first (stub, #912), with the same outcome.
#[tokio::test(flavor = "multi_thread")]
async fn a_let_go_beside_an_off_file_cut_short_hands_librqbit_none_of_its_pieces() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let saved: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let (held, at) = (gate.clone(), saved.clone());
    // Only a check in full waits: librqbit drops what it saved before one.
    let hook: super::super::storage::Hook = Arc::new(move |now| {
        let unsaved = at.lock().unwrap().as_ref().is_some_and(|p| !p.exists());
        if now == super::super::files::At::Read && unsaved {
            held.wait();
        }
    });
    let engine = engine_factory(dir.path(), super::super::files::Factory::default().with_hook(hook), Default::default()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    *saved.lock().unwrap() = Some(super::super::bitv::path(&dir.path().join("data/session"), &hash));
    // The other file is cut short before the first is taken: the let-go follows the Move to Trash on
    // its own, and one that came first would read the other file whole, with nothing to check.
    engine.command(id, TorrentCommand::SetPriority { files: vec![1], priority: Priority::Off }).await.unwrap();
    std::fs::File::options()
        .write(true)
        .open(dir.path().join("downloads/pack").join(name(&engine, id, 1).await))
        .unwrap()
        .set_len(0)
        .unwrap();
    gate.hold(true);
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    std::fs::remove_file(in_trash(dir.path(), &name(&engine, id, 0).await)).unwrap();
    until_let_go(&engine, id, 0).await;
    // Rule 6 reads the file set Off and cut short before the add-back (none of its pieces hash, so none
    // is kept): the add-back's own re-check of it (#910) finds nothing left to drop.
    let rechecked = engine.inspect(move |a| a.torrents[&id].rechecked).await;
    assert!(rechecked <= 1, "the file cut short, checked again at most once: {rechecked}");
    assert_eq!(progress(&engine, id).await, [0, 0], "neither had");
    assert_eq!(saved_pieces(dir.path(), &hash), 0, "nothing handed to librqbit");
    gate.hold(false);
    engine.stop().await;
}

/// #244's re-check, as #223's probe: a file deleted by hand is closed at once (its space freed); set
/// Off, its torrent seeds again. librqbit must offer none of its pieces then, or each peer that
/// asks for one fails to read and is dropped: it's let go of, as one moved to the Trash is. Here a
/// leecher finds the engine through a tracker, and gets every byte of the other file, and stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_deleted_by_hand_then_set_off_drops_no_peer() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerOptions, SessionOptions};
    let dir = temp();
    let leecher = librqbit::Session::new_with_opts(
        dir.path().join("leecher-session"),
        SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ratelimits: librqbit::limits::LimitsConfig { download_bps: std::num::NonZeroU32::new(256 << 10), upload_bps: None },
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let announce = tracker(leecher.listen_addr().expect("the leecher listens").port());
    let pack = dir.path().join("downloads/pack");
    std::fs::create_dir_all(&pack).unwrap();
    let size = 512 * 1024;
    for (name, byte) in [("a.bin", 3u8), ("b.bin", 5)] {
        std::fs::write(pack.join(name), (0..size).map(|n| (n % 241) as u8 ^ byte).collect::<Vec<u8>>()).unwrap();
    }
    let options = CreateTorrentOptions { name: None, trackers: vec![announce], piece_length: Some(16384) };
    let created = librqbit::create_torrent(&pack, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
    let bytes = created.as_bytes().unwrap().to_vec();
    let leech = dir.path().join("leech");
    std::fs::create_dir_all(&leech).unwrap();
    let opts = AddTorrentOptions { output_folder: Some(leech.to_str().unwrap().to_owned()), ..Default::default() };
    let Ok(AddTorrentResponse::Added(_, leeching)) = leecher.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(opts)).await else {
        panic!("added")
    };
    // Size checks, and the probes with them, as seldom as the service's own: a torrent that ran before
    // its let-go would meet the peer first.
    let engine = super::engine_size_checking_every(dir.path(), Duration::from_secs(3)).await;
    let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(bytes), true).await.unwrap().id;
    wait_for(&engine, id, Status::Done { reached: None }).await;
    let (first, second) = (name(&engine, id, 0).await, name(&engine, id, 1).await);
    let deleted = pack.join(&first);
    let open = open_on(&deleted);
    std::fs::remove_file(&deleted).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    for _ in 0..2000 {
        if open() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(open(), 0, "closed, its space freed");
    engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: proto::Priority::Off }).await.unwrap();
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    let whole = |s: &librqbit::TorrentStats| s.file_progress.get(1) == Some(&(size as u64));
    // Whenever it runs, librqbit offers none of the deleted file's pieces (its bitfield is every
    // piece it has, a file Off or not): a peer that asked for one would be dropped.
    let offered = || {
        engine.inspect(move |a| {
            let stats = a.torrents[&id].lib.torrent().map(|h| h.stats())?;
            matches!(stats.state, librqbit::TorrentStatsState::Live).then(|| stats.file_progress.first().copied().unwrap_or(0))
        })
    };
    for _ in 0..3000 {
        if let Some(had) = offered().await {
            assert_eq!(had, 0, "running, it offers pieces of the deleted file");
        }
        if whole(&leeching.stats()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(whole(&leeching.stats()), "the peer got the other file: {:?}", leeching.stats());
    assert_eq!(std::fs::read(leech.join(&second)).unwrap(), std::fs::read(pack.join(&second)).unwrap());
    // And stays, through what the engine does by itself: nothing it asks for drops it again.
    for _ in 0..2 {
        tokio::join!(polls(&engine, 1), size_checks(&engine, 1));
        let live = leeching.stats().live.map_or(0, |l| l.snapshot.peer_stats.live);
        assert_eq!(live, 1, "connected: {:?}", leeching.stats());
    }
    engine.stop().await;
}

/// What librqbit itself has of each file of torrent `id`, the pieces it offers peers: none while it
/// doesn't have it.
async fn librqbit_has(engine: &Engine, id: u64) -> Vec<u64> {
    engine.inspect(move |a| a.torrents[&id].lib.torrent().map(|h| h.stats().file_progress).unwrap_or_default()).await
}

/// Waits up to 10 seconds for librqbit to have torrent `id` (a start adds it after its first
/// snapshot), then what it has of each file.
async fn librqbit_has_once_added(engine: &Engine, id: u64) -> Vec<u64> {
    for _ in 0..1000 {
        let has = librqbit_has(engine, id).await;
        if !has.is_empty() {
            return has;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("librqbit never had torrent {id}");
}

/// #276: a file set Off, then moved out of its folder by hand (Finder's Move to Trash, emptied or
/// not) or deleted, is let go of: librqbit has none of its pieces, so it neither counts nor offers
/// them, and its row shows none of it. librqbit had it open, and read it through that.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_then_moved_away_by_hand_is_let_go_of() {
    for deleted in [false, true] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let source = valid_pack(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let hash = find(&engine, id).await.info_hash;
        engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
        assert_eq!(librqbit_has(&engine, id).await[0], 65536, "librqbit has it all, set Off");
        let path = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
        let finders = dir.path().join("finders-trash");
        std::fs::create_dir_all(&finders).unwrap();
        // Held at the let-go's gate: found gone, it shows none of it before librqbit lets go.
        engine.inspect(|a| a.hooks.letting_go_held = true).await;
        match deleted {
            false => std::fs::rename(&path, finders.join("a.bin")).unwrap(),
            true => std::fs::remove_file(&path).unwrap(),
        }
        size_checks(&engine, 1).await;
        assert_eq!(progress(&engine, id).await, [0, 65536], "found gone, its row shows none of it at once");
        assert_eq!(librqbit_has(&engine, id).await[0], 65536, "librqbit lets go once the gate opens");
        engine.inspect(|a| a.hooks.letting_go_held = false).await;
        for _ in 0..1000 {
            if librqbit_has(&engine, id).await.first() == Some(&0) && let_go(&engine, id).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(librqbit_has(&engine, id).await, [0, 65536], "librqbit offers none of it (deleted: {deleted})");
        assert_eq!(progress(&engine, id).await, [0, 65536], "its row shows none of it");
        assert_eq!(saved_pieces(dir.path(), &hash), 4, "the other file's only");
        assert_eq!(find(&engine, id).await.status, Status::Seeding);
        engine.stop().await;
    }
}

/// Rule 10: a file set Off and deleted while the service was stopped is still noted, so the start
/// checks the torrent in full, before librqbit is given the pieces it saved: it then has none of the
/// file, and saves none, with no size check needed (one an hour away).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_and_deleted_while_the_service_was_stopped_is_checked_at_the_start() {
    let dir = temp();
    let source = valid_pack(dir.path()).await;
    let (id, path) = {
        let engine = engine(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
        let path = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
        engine.stop().await;
        (id, path)
    };
    std::fs::remove_file(&path).unwrap();
    let engine = engine_size_checking_every(dir.path(), Duration::from_secs(3600)).await;
    assert_eq!(librqbit_has_once_added(&engine, id).await[0], 0, "librqbit has none of the file it was added with");
    until(&engine, id, |s| *s == Status::Seeding).await;
    assert_eq!(librqbit_progress(&engine, id).await, [0, 65536], "librqbit has none of the file");
    assert_eq!(progress(&engine, id).await, [0, 65536]);
    engine.stop().await;
}

/// #276: a file set Off and not at its path, set Normal again, is made there and downloaded from
/// nothing: the torrent isn't Missing files, which is for a file it gets that vanished. Whether a
/// Move to Trash took it (librqbit read it in the Trash, for its undo) or it was deleted by hand
/// and let go of: librqbit has none of it either way.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_set_off_and_gone_set_normal_again_downloads_from_nothing() {
    for trashed in [true, false] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let source = valid_pack(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let path = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
        match trashed {
            true => engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap(),
            false => {
                engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Off }).await.unwrap();
                std::fs::remove_file(&path).unwrap();
                for _ in 0..1000 {
                    if librqbit_has(&engine, id).await.first() == Some(&0) && let_go(&engine, id).await {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
        }
        engine.command(id, TorrentCommand::SetPriority { files: vec![0], priority: Priority::Normal }).await.unwrap();
        for _ in 0..1000 {
            if librqbit_has(&engine, id).await.first() == Some(&0) && let_go(&engine, id).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        size_checks(&engine, 3).await;
        assert_eq!(find(&engine, id).await.status, Status::Downloading, "trashed: {trashed}");
        assert_eq!(librqbit_has(&engine, id).await, [0, 65536], "librqbit has none of it (trashed: {trashed})");
        let details = engine.details(id).await.unwrap();
        assert!(details.files[0].on_disk && path.exists(), "made at its path (trashed: {trashed})");
        assert_eq!(details.files[0].progress_bytes, Some(0));
        engine.stop().await;
    }
}

/// What librqbit itself counts of each file of torrent `id` (its stats), not what the row shows: a
/// file Off in the Trash shows 0 whatever librqbit has (#276).
async fn librqbit_progress(engine: &Engine, id: u64) -> Vec<u64> {
    engine.inspect(move |a| a.torrents[&id].lib.torrent().map(|h| h.stats().file_progress).unwrap_or_default()).await
}

/// Waits up to 10 seconds for librqbit's own count of torrent `id`'s file `file` to be `want`, the
/// torrent let go of what it's to let go of: the count it ends with.
async fn until_librqbit_counts(engine: &Engine, id: u64, file: usize, want: u64) -> Vec<u64> {
    let mut counted = Vec::new();
    for _ in 0..1000 {
        counted = librqbit_progress(engine, id).await;
        if counted.get(file) == Some(&want) && let_go(engine, id).await {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    counted
}

/// ADR 0014: a Move to Trash forgets the file at once. librqbit's storage closes it as it goes,
/// and the torrent is added back without its pieces, so librqbit has none of them to offer (it
/// stops seeding it) and saves none; the other file keeps its own, and seeds. Added back, librqbit
/// only samples a few of the other file's 4 pieces: had it been given the file's pieces too, it would
/// fail to read one in the Trash and check them all.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_trash_forgets_the_file_and_stops_seeding_it() {
    let dir = temp();
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let engine = engine_counting(dir.path(), reads.clone()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    let first = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
    let open = open_on(&first);
    assert!(open() > 0, "open as it seeds");
    settled(&engine).await;
    reads.store(0, Ordering::SeqCst);
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    assert_eq!(open(), 0, "closed as it went: nothing reads it in the Trash");
    assert_eq!(until_librqbit_counts(&engine, id, 0, 0).await, [0, 65536], "none of its pieces had, so none offered");
    settled(&engine).await;
    let reads = reads.load(Ordering::SeqCst);
    assert!((1..=4).contains(&reads), "added back with the other file's pieces only, sampled: {reads} reads");
    assert_eq!(saved_pieces(dir.path(), &hash), 4, "nor saved: the other file's only");
    assert_eq!(progress(&engine, id).await, [0, 65536]);
    assert_eq!(find(&engine, id).await.status, Status::Seeding, "the other file seeds");
    engine.stop().await;
}

/// ADR 0014: the undo of a Move to Trash puts the file back, its priority as it was, and checks the
/// torrent, which reads it at its path: Checking (held here), then whole and seeding again.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_move_to_trash_puts_the_file_back_and_checks_the_torrent() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = Opens(gate.clone());
    let engine = engine_reading(dir.path(), Arc::default(), gate.clone()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let first = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
    let before = std::fs::read(&first).unwrap();
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    until_librqbit_counts(&engine, id, 0, 0).await;
    gate.hold(true);
    engine.undo().await.unwrap();
    assert_eq!(std::fs::read(&first).unwrap(), before, "back at its path");
    until(&engine, id, |s| *s == Status::Checking).await;
    assert!(eventually(10, || gate.waiting()).await, "the check reads it");
    assert_eq!(engine.details(id).await.unwrap().files[0].priority, Priority::Normal, "its priority as it was");
    gate.hold(false);
    wait_for(&engine, id, Status::Seeding).await;
    assert_eq!(librqbit_progress(&engine, id).await, [65536, 65536], "checked: whole again");
    assert!(stack(&engine).await.is_empty());
    engine.stop().await;
}

/// Writes other bytes of the same length at `path`, as an editor saving over the file does: a new
/// file renamed onto it, so librqbit's handle is to the one that lost its name.
fn replace_by_hand(path: &Path) {
    let new = path.with_extension("new");
    std::fs::write(&new, vec![9u8; 65536]).unwrap();
    std::fs::rename(&new, path).unwrap();
}

/// #268, found by the engine model: a file overwritten by hand, then sent to the Trash with Move to
/// Trash (the file librqbit has open isn't the one that goes), still had its pieces counted by
/// librqbit, and offered them, after the Move to Trash and after a restart. The row hides it (a file
/// Off in the Trash shows 0 %, #278), so it's librqbit's own count that's compared: none of the
/// replaced file's pieces, saved or counted, the other file's as they were.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_replaced_by_hand_then_moved_to_the_trash_has_none_of_its_pieces_counted_by_librqbit() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    let first = name(&engine, id, 0).await;
    assert_eq!(librqbit_progress(&engine, id).await, [65536, 65536]);
    replace_by_hand(&dir.path().join("downloads/pack").join(&first));
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    assert_eq!(until_librqbit_counts(&engine, id, 0, 0).await, [0, 65536], "librqbit counts none of the replaced file");
    assert_eq!(saved_pieces(dir.path(), &hash), 4, "nor has it saved any of it: the other file's only");
    assert_eq!(std::fs::read(in_trash(dir.path(), &first)).unwrap(), vec![9u8; 65536], "what went to the Trash is the file there, whole");

    // As a restart finds it.
    engine.stop().await;
    drop(engine);
    let engine = super::engine(dir.path()).await;
    sampled(&engine, id).await;
    assert_eq!(until_librqbit_counts(&engine, id, 0, 0).await, [0, 65536], "after a restart too");
    assert_eq!(saved_pieces(dir.path(), &hash), 4);
    engine.stop().await;
}

/// #268's question: the undo of that Move to Trash puts the file back with none of its pieces
/// counted (it holds the bytes written by hand, not the torrent's), whether the undo comes before
/// librqbit has let go of them or after; its check finds the other file whole.
/// The put-back file is the one that was written, and the torrent doesn't count it as whole.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_move_to_trash_of_a_file_replaced_by_hand_puts_it_back_with_none_of_its_pieces_counted() {
    for at_once in [true, false] {
        let dir = temp();
        let engine = engine(dir.path()).await;
        let source = valid_pack(dir.path()).await;
        let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        let first = name(&engine, id, 0).await;
        let path = dir.path().join("downloads/pack").join(&first);
        replace_by_hand(&path);
        engine.command(id, TorrentCommand::TrashFiles { files: vec![0, 1] }).await.unwrap();
        if !at_once {
            until_librqbit_counts(&engine, id, 0, 0).await;
        }
        engine.undo().await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), vec![9u8; 65536], "{at_once}: the file written by hand is back");
        // Its check reads both: the other file is whole again once it's over.
        let counted = until_librqbit_counts(&engine, id, 1, 65536).await;
        assert_eq!(counted[0], 0, "{at_once}: none of the file put back is counted: {counted:?}");
        assert_eq!(counted[1], 65536, "{at_once}: the other file, whole where it went and back, is");
        // Files don't match (the file put back isn't the torrent's, ADR 0015 rule 2): the row shows no number.
        wait_for(&engine, id, Status::FilesDontMatch).await;
        let t = find(&engine, id).await;
        let shown: Vec<Option<u64>> = engine.details(id).await.unwrap().files.iter().map(|f| f.progress_bytes).collect();
        assert_eq!((t.status, shown), (Status::FilesDontMatch, vec![None, None]), "{at_once}: nor does the row show it");
        engine.stop().await;
    }
}

/// #289 review: a Move to Trash of a file replaced by hand closes librqbit's handle to the file it
/// had open (the one that lost its name) as it goes, not at the next probe of the watch or the
/// add-back: both are held back here (the let-go, and the probe an hour away).
#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_trash_closes_the_handle_to_a_file_replaced_by_hand_before_the_let_go() {
    let dir = temp();
    // No probe of the watch (which closes a file with no name left too) comes meanwhile.
    let engine = engine_size_checking_every(dir.path(), Duration::from_secs(3600)).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // Paused: running, a file replaced is checked at once (rule 3, #1157).
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let path = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
    let open = open_on(&path);
    // On its drive's thread, which the Pause doesn't wait for (#835).
    assert!(eventually(10, || open() == 0).await, "let go of as it was paused (#1157)");
    // The file librqbit had open keeps another name (moved aside by hand), so it isn't one gone for
    // good, which the watch closes on its own.
    std::fs::hard_link(&path, dir.path().join("kept.bin")).unwrap();
    replace_by_hand(&path);
    engine.inspect(|a| a.hooks.letting_go_held = true).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0] }).await.unwrap();
    assert_eq!(open(), 0, "the handle to the file replaced is closed while the let-go waits");
    assert_eq!(librqbit_progress(&engine, id).await[0], 65536, "librqbit hasn't been added back yet");
    engine.inspect(|a| a.hooks.letting_go_held = false).await;
    engine.stop().await;
}

/// #289 review: an undo that comes before librqbit has let go of the replaced file's pieces still
/// counts them, so the undo asks a check (the put-back file isn't the one they were of); it reads
/// the file written by hand and finds none. Never counts a piece whose bytes it can't read: the
/// check is harmless, and with none asked librqbit would count the torrent's bytes as the file's.
#[tokio::test(flavor = "multi_thread")]
async fn the_undo_of_a_move_to_trash_of_a_file_replaced_by_hand_before_the_let_go_checks_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let path = dir.path().join("downloads/pack").join(name(&engine, id, 0).await);
    replace_by_hand(&path);
    engine.inspect(|a| a.hooks.letting_go_held = true).await;
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0, 1] }).await.unwrap();
    engine.undo().await.unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), vec![9u8; 65536], "the file written by hand is back");
    // The let-go is still held: only a check can have dropped the pieces. Waited for till both counts
    // are as the undo's check leaves them, not the first 0 for the file put back: the check rule 3 asks
    // of the file replaced, under way as the files go to the Trash, can read both there and end with
    // neither counted, after the undo; librqbit counts that until the actor sees it end and checks
    // again, for the undo (#1266).
    let mut counted = Vec::new();
    for _ in 0..1000 {
        counted = librqbit_progress(&engine, id).await;
        if counted == [0, 65536] {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(counted.first(), Some(&0), "the check found none of the file put back: {counted:?}");
    assert_eq!(counted.get(1), Some(&65536), "the other file, never touched, keeps its own: {counted:?}");
    engine.inspect(|a| a.hooks.letting_go_held = false).await;
    engine.stop().await;
}

/// A torrent of two files, 24576 and 40960 bytes, already in `downloads`, so adding it checks to
/// everything valid: piece 1 (16384..32768 with pieces of 16384) is shared by both.
async fn uneven_pack(dir: &Path) -> AddSource {
    let folder = dir.join("downloads/pack");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, len, byte) in [("a.bin", 24576usize, 1u8), ("b.bin", 40960, 2)] {
        std::fs::write(folder.join(name), (0..len).map(|n| (n % 251) as u8 ^ byte).collect::<Vec<u8>>()).unwrap();
    }
    let options = librqbit::CreateTorrentOptions { name: None, trackers: vec![], piece_length: Some(16384) };
    let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
    let created = librqbit::create_torrent(&folder, options, &spawner).await.unwrap();
    AddSource::TorrentFile(created.as_bytes().unwrap().to_vec())
}

/// #289 review: a piece across the boundary of a replaced file and one that wasn't is let go of for
/// both (what librqbit has of it was read from the replaced file), so the neighbour loses just that
/// piece's bytes in it and keeps the rest.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_shared_with_a_file_replaced_by_hand_is_let_go_of_for_the_neighbour_too() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = uneven_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let hash = find(&engine, id).await.info_hash;
    // librqbit lists them in its own order: the file of 24576 bytes is the one replaced.
    let counted = librqbit_progress(&engine, id).await;
    let small = counted.iter().position(|&n| n == 24576).expect("the small file");
    let big = 1 - small;
    assert_eq!(counted[big], 40960);
    let first = name(&engine, id, small).await;
    // Paused: running, a file replaced is checked at once (rule 3, #1157).
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    let new = dir.path().join("downloads/pack/new");
    std::fs::write(&new, vec![9u8; 24576]).unwrap();
    std::fs::rename(&new, dir.path().join("downloads/pack").join(&first)).unwrap();
    engine.command(id, TorrentCommand::TrashFiles { files: vec![small] }).await.unwrap();
    // The replaced file's pieces go with piece 1, which the neighbour shares: it loses the 8192
    // bytes of it that are its own, and keeps the rest.
    let counted = until_librqbit_counts(&engine, id, small, 0).await;
    assert_eq!(counted[big], 40960 - 8192, "{counted:?}");
    assert_eq!(saved_pieces(dir.path(), &hash), 2, "pieces 2 and 3 only");
    engine.stop().await;
}

/// #1070: a file edited by hand, which a Check finds isn't the torrent's though the piece it shares with
/// a neighbour still hashes. Deleted, the torrent downloads its own, and that piece with it, the rest of
/// the neighbour kept; the neighbour, which a note names, deleted too is Missing files.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_found_the_persons_then_deleted_is_downloaded_with_the_piece_it_shares() {
    use std::os::unix::fs::FileExt;
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = uneven_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let small = librqbit_progress(&engine, id).await.iter().position(|&n| n == 24576).expect("the small file");
    let big = 1 - small;
    let (edited, whole) = (file(dir.path(), &name(&engine, id, small).await), file(dir.path(), &name(&engine, id, big).await));
    // The piece that's the small file's alone: its first 16384 bytes, or its last if it's the second.
    let at = if small == 0 { 0 } else { 8192 };
    std::fs::OpenOptions::new().write(true).open(&edited).unwrap().write_all_at(&[0xee; 16384], at).unwrap();
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    let bytes = std::fs::read(&whole).unwrap();
    std::fs::remove_file(&edited).unwrap();
    wait_for(&engine, id, Status::Downloading).await;
    let counted = until_librqbit_counts(&engine, id, small, 0).await;
    assert_eq!(counted[big], 40960 - 8192, "the piece they share isn't had: {counted:?}");
    until_actor(&engine, "its own made", move |_| edited.exists()).await;
    assert_eq!(std::fs::read(&whole).unwrap(), bytes, "the neighbour's bytes stay");
    std::fs::remove_file(&whole).unwrap();
    wait_for(&engine, id, Status::MissingFiles).await;
    engine.stop().await;
}

/// #369: what a peer is sent of a file written by hand, then moved to the Trash: after its undo, only
/// what the undo's check read at its path (all of one written back as it was, though librqbit had none of it
/// before the move; none of one overwritten, which isn't the torrent's: its files don't match, #374);
/// after a move the trash refused, none, whatever is there.
#[tokio::test(flavor = "multi_thread")]
async fn a_peer_is_sent_of_a_file_written_by_hand_only_what_the_undo_of_its_move_to_trash_checked() {
    use librqbit::{AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerOptions, SessionOptions};
    const LEN: u64 = 65536;
    // (The bytes written are the torrent's, the trash refuses the file, what's had of it then.)
    for (valid, refused, want) in [(true, false, LEN), (false, false, 0), (true, true, 0)] {
        let case = format!("valid {valid}, refused {refused}");
        let dir = temp();
        let options = SessionOptions {
            dht: None,
            disable_trackers: true,
            disable_local_service_discovery: true,
            listen: Some(ListenerOptions { listen_addr: ([127, 0, 0, 1], 0).into(), ..Default::default() }),
            ..Default::default()
        };
        let leecher = librqbit::Session::new_with_opts(dir.path().join("leecher-session"), options).await.unwrap();
        let announce = tracker(leecher.listen_addr().expect("the leecher listens").port());
        let pack = dir.path().join("downloads/pack");
        std::fs::create_dir_all(&pack).unwrap();
        for (name, byte) in [("a.bin", 3u8), ("b.bin", 5)] {
            std::fs::write(pack.join(name), (0..LEN).map(|n| (n % 241) as u8 ^ byte).collect::<Vec<u8>>()).unwrap();
        }
        let options = CreateTorrentOptions { name: None, trackers: vec![announce], piece_length: Some(16384) };
        let created = librqbit::create_torrent(&pack, options, &librqbit::spawn_utils::BlockingSpawner::new(1)).await.unwrap();
        let bytes = created.as_bytes().unwrap().to_vec();
        let leech = dir.path().join("leech");
        std::fs::create_dir_all(&leech).unwrap();
        let opts = AddTorrentOptions { output_folder: Some(leech.to_str().unwrap().to_owned()), ..Default::default() };
        let Ok(AddTorrentResponse::Added(_, leeching)) = leecher.add_torrent(AddTorrent::from_bytes(bytes.clone()), Some(opts)).await
        else {
            panic!("added")
        };
        // Added stopped with the file not there, so librqbit has none of it, then written by hand.
        let refusing = Arc::new(Mutex::new(Vec::new()));
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, refusing.clone(), Default::default()).await;
        let (first, second) = (pack.join("a.bin"), pack.join("b.bin"));
        let original = std::fs::read(&first).unwrap();
        std::fs::remove_file(&first).unwrap();
        let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(bytes), true).await.unwrap().id;
        wait_for(&engine, id, Status::Paused).await;
        let file = if name(&engine, id, 0).await == "a.bin" { 0 } else { 1 };
        assert_eq!(librqbit_progress(&engine, id).await[file], 0, "{case}");
        let written = if valid { original } else { vec![9u8; LEN as usize] };
        let new = dir.path().join("new.bin");
        std::fs::write(&new, &written).unwrap();
        std::fs::rename(&new, &first).unwrap();
        if refused {
            refusing.lock().unwrap().push(first.clone());
            engine.command(id, TorrentCommand::TrashFiles { files: vec![file] }).await.unwrap_err();
        } else {
            engine.command(id, TorrentCommand::TrashFiles { files: vec![file] }).await.unwrap();
            engine.undo().await.unwrap();
        }
        assert_eq!(std::fs::read(&first).unwrap(), written, "{case}: what was written is at the path");
        let counted = until_librqbit_counts(&engine, id, file, want).await;
        assert_eq!((counted[file], counted[1 - file]), (want, LEN), "{case}");
        // Overwritten, none of it the torrent's, and back Normal: not its own (#374), so the torrent
        // doesn't run, and nothing of it is sent or written.
        if !valid && !refused {
            wait_for(&engine, id, Status::FilesDontMatch).await;
            let asked = engine.command(id, TorrentCommand::Resume).await.unwrap_err();
            assert!(matches!(super::deny::refusal_of(asked), TorrentRefusal::AsksFirst { .. }), "{case}");
            wait_for(&engine, id, Status::FilesDontMatch).await;
            assert_eq!(std::fs::read(&first).unwrap(), written, "{case}: as it was written");
            engine.stop().await;
            leecher.stop().await;
            continue;
        }
        // The engine finds the leecher only now, as it starts.
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        for _ in 0..1500 {
            if leeching.stats().progress_bytes == want + LEN {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // Two polls of librqbit since, a whole one between them: what would follow has.
        polls(&engine, 2).await;
        let stats = leeching.stats();
        assert_eq!((stats.file_progress[file], stats.file_progress[1 - file]), (want, LEN), "{case}");
        // Counted as received whatever its hash: nothing else was sent.
        assert_eq!(stats.live.expect("live").snapshot.fetched_bytes, want + LEN, "{case}");
        assert_eq!(std::fs::read(leech.join("b.bin")).unwrap(), std::fs::read(&second).unwrap(), "{case}");
        if want > 0 {
            assert_eq!(std::fs::read(leech.join("a.bin")).unwrap(), written, "{case}");
        }
        engine.stop().await;
        leecher.stop().await;
    }
}

/// Rule 6 at a start: a torrent whose let-go a crash cut short (its flag set) has what librqbit saved
/// of it forgotten, so it's checked in full, and the flag is cleared; one without the flag keeps it.
#[test]
fn a_start_forgets_what_librqbit_saved_of_a_torrent_whose_let_go_a_crash_cut_short() {
    let dir = temp();
    let session = dir.path().join("session");
    std::fs::create_dir_all(&session).unwrap();
    let destination = proto::AbsolutePath::new(dir.path().join("downloads")).unwrap();
    let record = |hash: &str, id, letting_go| {
        std::fs::write(super::super::bitv::path(&session, hash), [0xff]).unwrap();
        let mut record = super::super::store::Record::new(hash.into(), id, None, destination.clone(), Vec::new(), Default::default());
        record.phase = super::super::store::RecordPhase::Whole { unchecked: false, letting_go, moving: None };
        record
    };
    let mut records = [record("aa", 1, true), record("bb", 2, false)];
    super::super::actor::checks_at_start(&mut records, &session, &Default::default());
    assert!(!super::super::bitv::path(&session, "aa").exists(), "forgotten: checked in full");
    assert!(!records[0].phase.letting_go(), "cleared");
    assert!(super::super::bitv::path(&session, "bb").exists(), "kept");
}

/// What's in `folder`, by name, or `None` if it isn't there.
fn entries(folder: &Path) -> Option<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(folder).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    Some(names)
}

/// #993: a Move to Trash of every file leaves the torrent in the list with its files Off, so its folder
/// stays, empty (nothing of Phantom's in it, nothing of the person's), and ⌘Z puts every file back.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_trash_of_every_file_leaves_the_torrents_folder_and_only_it() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let pack = dir.path().join("downloads/pack");
    let before = (std::fs::read(pack.join("a.bin")).unwrap(), std::fs::read(pack.join("b.bin")).unwrap());
    engine.command(id, TorrentCommand::TrashFiles { files: vec![0, 1] }).await.unwrap();
    until_let_go(&engine, id, 0).await;
    until_let_go(&engine, id, 1).await;
    assert_eq!(entries(&pack), Some(vec![]), "the folder stays, with nothing in it");
    engine.undo().await.unwrap();
    assert_eq!((std::fs::read(pack.join("a.bin")).unwrap(), std::fs::read(pack.join("b.bin")).unwrap()), before, "⌘Z puts every file back");
    engine.stop().await;
}

/// A Delete takes the torrent off the list, so the folder it leaves empty goes (rule 8's tidy).
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_of_every_file_tidies_the_torrents_folder_away() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    let pack = dir.path().join("downloads/pack");
    engine.command(id, TorrentCommand::Delete).await.unwrap();
    assert!(engine.listing().await.is_empty());
    assert_eq!(entries(&pack), None, "the folder went with the torrent");
    engine.stop().await;
}

/// Phantom quits as a Move to Trash runs: the stop waits for it and lets go of the file. The next start
/// has nothing to check.
#[tokio::test(flavor = "multi_thread")]
async fn a_quit_as_a_move_to_trash_runs_leaves_no_check() {
    let dir = temp();
    let trash = super::super::trash::Gate::default();
    let _opens = OpensTrash(trash.clone());
    let engine = engine_factory(dir.path(), super::super::files::Factory::default(), trash.clone()).await;
    let source = valid_pack(dir.path()).await;
    let id = add(&engine, &dir.path().join("downloads"), source, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    super::super::trash::hold(&trash, true);
    let _moving = engine.sent(id, TorrentCommand::TrashFiles { files: vec![0] }).await;
    held_at_the_gate(&trash).await;
    tokio::join!(engine.stop(), async {
        stop_begun(&engine).await;
        super::super::trash::hold(&trash, false);
    });
    drop(engine);
    let data = dir.path().join("data");
    let records = super::super::store::Store::load(&data, &data.join("session")).unwrap().records;
    let flagged = records.iter().any(|r| r.id == id && r.phase.letting_go());
    let gate = Arc::new(super::super::files::Gate::default());
    let _full = Opens(gate.clone());
    gate.hold(true);
    let factory = super::super::files::Factory::default().holding_full_checks(gate.clone(), dir.path().join("data/session"));
    let engine = engine_factory(dir.path(), factory, Default::default()).await;
    until(&engine, id, |s| matches!(s, Status::Seeding | Status::Checking)).await;
    polls(&engine, 3).await;
    let status = find(&engine, id).await.status;
    gate.hold(false);
    assert_eq!((flagged, status), (false, Status::Seeding), "its let-go still flagged, and what the next start does");
    engine.stop().await;
}

/// A relay to the peer on local `port`: its port. Once a piece is asked for, which `asked` says, nothing more of the
/// peer's gets through till `open`.
async fn relay(port: u16, asked: Arc<AtomicBool>, open: Arc<tokio::sync::Notify>) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    let relay = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = relay.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut from, _)) = relay.accept().await {
            let Ok(mut to) = TcpStream::connect(("127.0.0.1", port)).await else { continue };
            let (asked, open) = (asked.clone(), open.clone());
            tokio::spawn(async move {
                let ((mut asks, mut gets), (mut gives, mut told)) = (from.split(), to.split());
                let ask = async {
                    let (mut all, mut buf) = (Vec::new(), [0; 4096]);
                    while let Ok(n @ 1..) = asks.read(&mut buf).await {
                        all.extend_from_slice(&buf[..n]);
                        // BEP 3's request: its length, 13, then its id, 6. Said before the peer can answer.
                        if all.windows(5).any(|w| w == [0, 0, 0, 13, 6]) {
                            asked.store(true, Ordering::SeqCst);
                        }
                        if told.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                let give = async {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = gives.read(&mut buf).await {
                        if asked.load(Ordering::SeqCst) {
                            open.notified().await;
                            open.notify_one();
                        }
                        if gets.write_all(&buf[..n]).await.is_err() {
                            break;
                        }
                    }
                };
                tokio::select! {
                    () = ask => {}
                    () = give => {}
                }
            });
        }
    });
    at
}

/// ADR 0014: a trashed file has no kept-aside parts. A piece of `a.bin` on its way as a Move to Trash took the file
/// comes aside; once the file's back it isn't in it, so a check doesn't count it, and a stopped torrent isn't Done over
/// a file with a hole (#1634). Back by ⌘Z, or put back by hand and set Normal; resumed, it's got again.
#[tokio::test(flavor = "multi_thread")]
async fn a_piece_that_comes_as_its_file_goes_to_the_trash_isnt_had_once_the_file_is_back() {
    async fn back(by_hand: bool) {
        let dir = temp();
        let (seeded, film) = (dir.path().join("seed/film"), dir.path().join("downloads/film"));
        let whole = super::checks::bytes(4 * PIECE, 3);
        // On disk but for its second piece; b.bin whole.
        let half = [&whole[..PIECE], &vec![0; PIECE], &whole[2 * PIECE..]].concat();
        for (folder, a) in [(&seeded, &whole), (&film, &half)] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("a.bin"), a).unwrap();
            std::fs::write(folder.join("b.bin"), super::checks::bytes(2 * PIECE, 5)).unwrap();
        }
        let (_seeder, torrent, hash, port) = seed(dir.path(), &seeded, PIECE as u32).await;
        let (asked, open) = (Arc::new(AtomicBool::new(false)), Arc::new(tokio::sync::Notify::new()));
        let announce = tracker(relay(port, asked.clone(), open.clone()).await);
        let info = torrent.windows(6).position(|w| w == b"4:info").unwrap();
        let torrent = [format!("d8:announce{}:{announce}", announce.len()).as_bytes(), &torrent[info..]].concat();
        let trash = super::super::trash::Gate::default();
        let _opens = OpensTrash(trash.clone());
        let engine = engine_factory(dir.path(), super::super::files::Factory::default(), trash.clone()).await;
        let id = add(&engine, &dir.path().join("downloads"), AddSource::TorrentFile(torrent), false).await.unwrap().id;
        assert!(eventually(20, || asked.load(Ordering::SeqCst)).await, "the piece is asked for");
        let a = index_of(&engine, id, "a.bin").await;
        super::super::trash::hold(&trash, true);
        let trashing = engine.sent(id, TorrentCommand::TrashFiles { files: vec![a] }).await;
        held_at_the_gate(&trash).await;
        open.notify_one();
        let aside = move |x: &super::super::actor::Actor| x.factory.storage().torrent(&hash).slots.parts().bytes(a) == PIECE as u64;
        until_actor(&engine, "the piece comes, aside", aside).await;
        super::super::trash::hold(&trash, false);
        trashing.await.unwrap();
        engine.command(id, TorrentCommand::Pause).await.unwrap();
        wait_for(&engine, id, Status::Done { reached: None }).await;
        let path = film.join("a.bin");
        if by_hand {
            let went = std::fs::read_dir(dir.path().join("trash")).unwrap().next().unwrap().unwrap().path();
            std::fs::rename(went, &path).unwrap();
            engine.command(id, TorrentCommand::SetPriority { files: vec![a], priority: Priority::Normal }).await.unwrap();
        } else {
            engine.undo().await.unwrap();
        }
        until(&engine, id, |s| *s != Status::Checking).await;
        settled(&engine).await;
        assert!(std::fs::read(&path).unwrap() == half, "by hand {by_hand}: as it went");
        assert_eq!(find(&engine, id).await.status, Status::Paused, "by hand {by_hand}: a.bin's second piece isn't in it");
        engine.command(id, TorrentCommand::Resume).await.unwrap();
        let got = eventually(20, || std::fs::read(&path).is_ok_and(|b| b == whole)).await;
        assert!(got, "by hand {by_hand}: got again");
        engine.stop().await;
    }
    tokio::join!(back(false), back(true));
}
