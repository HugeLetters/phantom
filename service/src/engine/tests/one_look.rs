//! #1407: a torrent's files are looked at by a job, for as long as it takes. A drive that answers slowly holds up
//! only the torrent looked at, and is no silent one.

use super::super::drives::{self, Patience, Silence};
use super::*;

/// At [`SLOW`] each, one look takes longer than the drive is waited for ([`PATIENCE`]).
const FILES: usize = 30;
const SLOW: Duration = Duration::from_millis(50);
const PATIENCE: Patience = Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(60) };

/// A torrent of [`FILES`] files that runs, all of them made, on a drive slow from now on, and one elsewhere.
struct Slow {
    engine: Engine,
    id: u64,
    elsewhere: u64,
    downloads: PathBuf,
    drive: Silence,
}

async fn slow(dir: &Path, patience: Patience) -> Slow {
    let engine = engine(dir).await;
    let downloads = dir.join("downloads");
    let elsewhere = add(&engine, &dir.join("other"), complete_torrent_in(dir, "other", 7).await, false).await.unwrap().id;
    wait_for(&engine, elsewhere, Status::Seeding).await;
    let names: Vec<String> = (0..FILES).map(|n| format!("f{n}")).collect();
    let torrent = multi_file_torrent(&names.iter().map(String::as_str).collect::<Vec<_>>());
    let id = add(&engine, &downloads, torrent, false).await.unwrap().id;
    until_actor(&engine, "it runs", move |a| a.torrents[&id].started == 1).await;
    settled(&engine).await;
    let drive = drives::silence(&downloads, patience);
    drive.slow(SLOW);
    drive.answers(true);
    Slow { engine, id, elsewhere, downloads, drive }
}

impl Slow {
    async fn path(&self, index: usize) -> PathBuf {
        self.engine
            .inspect({
                let id = self.id;
                move |a| a.torrents[&id].record.paths()[index].clone()
            })
            .await
    }

    /// How many files were looked at from `command`'s arrival till it had moved the file at `path`: once it's answered.
    async fn looks_until_gone(&self, command: TorrentCommand, path: &Path) -> usize {
        let from = self.drive.looks();
        let answer = tokio::spawn(self.engine.command_later(self.id, command));
        assert!(eventually(20, || !path.exists()).await, "never moved");
        let looks = self.drive.looks() - from;
        answer.await.unwrap().unwrap();
        looks
    }

    /// Pauses it, the files it wrote noted before the drive is slow again: none of those looks is counted.
    async fn pauses(&self) {
        self.drive.slow(Duration::ZERO);
        self.engine.command(self.id, TorrentCommand::Pause).await.unwrap();
        settled(&self.engine).await;
        self.drive.slow(SLOW);
    }

    /// Waits until `more` files were looked at from now.
    async fn looks(&self, more: usize) {
        let from = self.drive.looks();
        assert!(eventually(20, || self.drive.looks() >= from + more).await, "nothing looks at its files");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_deleted_among_many_on_a_slow_drive_is_noticed_and_holds_up_no_other_torrent() {
    let dir = temp();
    let slow = slow(dir.path(), PATIENCE).await;
    std::fs::remove_file(slow.path(7).await).unwrap();
    slow.looks(1).await;
    // Its look goes no further for now.
    slow.drive.folder_answers();
    slow.drive.answers(false);
    assert!(eventually(20, || slow.drive.held() > 0).await, "no look is under way");
    slow.engine.command(slow.elsewhere, TorrentCommand::Pause).await.unwrap();
    assert!(slow.drive.held() > 0, "the Pause waited for the look");
    slow.drive.answers(true);
    wait_for(&slow.engine, slow.id, Status::MissingFiles).await;
    assert_eq!(slow.drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    slow.engine.stop().await;
}

/// A look already past a file deleted by hand doesn't answer for the command right behind the change.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_behind_a_change_by_hand_waits_for_a_look_begun_after_it() {
    let dir = temp();
    let slow = slow(dir.path(), PATIENCE).await;
    slow.pauses().await;
    slow.looks(FILES / 4).await;
    let (first, last) = (slow.path(0).await, slow.path(FILES - 1).await);
    std::fs::remove_file(&first).unwrap();
    let looks = slow.looks_until_gone(TorrentCommand::TrashFiles { files: vec![0, FILES - 1] }, &last).await;
    assert!(looks >= FILES, "it went by the look under way: {looks} files looked at since");
    let undoable = slow.engine.subscribe().borrow().snapshot.undo.clone();
    assert!(
        matches!(undoable.last().map(|u| &u.action), Some(proto::UndoAction::TrashFiles { count: 1 })),
        "the one deleted wasn't there to move: {undoable:?}"
    );
    slow.engine.stop().await;
}

/// News of changes that never stops asks for looks without end; a command waits for the first begun after it.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_waits_for_no_look_past_the_first_begun_after_it() {
    let dir = temp();
    let slow = slow(dir.path(), PATIENCE).await;
    slow.pauses().await;
    let news = {
        let (actor, changed) = (slow.engine.actor.clone(), slow.downloads.clone());
        tokio::spawn(async move {
            let mut every = tokio::time::interval(Duration::from_millis(10));
            loop {
                every.tick().await;
                let _ = actor.send(super::super::actor::Message::FilesChanged(vec![changed.clone()])).await;
            }
        })
    };
    slow.looks(FILES).await;
    let (id, path) = (slow.id, slow.path(0).await);
    let trashing = tokio::spawn(slow.engine.command_later(id, TorrentCommand::TrashFiles { files: vec![0] }));
    // From when it waits for its look: before, it waits its turn behind the news.
    until_actor(&slow.engine, "it waits for a look", move |a| a.awaits_look(id)).await;
    let from = slow.drive.looks();
    assert!(eventually(20, || !path.exists()).await, "never moved");
    let looks = slow.drive.looks() - from;
    news.abort();
    trashing.await.unwrap().unwrap();
    assert!(looks < 2 * FILES, "{looks} files looked at before it began");
    slow.engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_answers_slowly_but_steadily_is_never_unavailable() {
    let dir = temp();
    // A look takes longer than a silent drive has.
    let patience = Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(1) };
    let slow = slow(dir.path(), patience).await;
    let from = slow.drive.looks();
    let mut seen = std::collections::BTreeSet::new();
    let whole = eventually(20, || slow.drive.looks() >= from + 3 * FILES);
    tokio::pin!(whole);
    loop {
        tokio::select! {
            whole = &mut whole => { assert!(whole, "its files aren't looked at"); break }
            status = async { find(&slow.engine, slow.id).await.status } => { seen.insert(format!("{status:?}")); tokio::time::sleep(Duration::from_millis(5)).await }
        }
    }
    assert!(!seen.iter().any(|s| s.contains("Unavailable") || s.contains("Waiting") || s.contains("CantOpen")), "{seen:?}");
    assert_eq!(seen.len(), 1, "{seen:?}");
    slow.engine.stop().await;
}

/// A Delete that waits for its look as the engine stops isn't decided on what was seen before: its files can't be looked
/// at in the time a stop has, so nothing goes, nor does the person's file put there meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_waiting_for_its_look_as_the_engine_stops_leaves_a_file_put_there_since() {
    let dir = temp();
    let slow = slow(dir.path(), PATIENCE).await;
    let path = slow.path(0).await;
    let theirs = dir.path().join("theirs");
    std::fs::write(&theirs, vec![7; 1 << 20]).unwrap();
    std::fs::rename(&theirs, &path).unwrap();
    let deleting = tokio::spawn(slow.engine.command_later(slow.id, TorrentCommand::Delete));
    let id = slow.id;
    until_actor(&slow.engine, "its look is under way", move |a| a.torrents[&id].looks()).await;
    slow.engine.stop().await;
    assert!(deleting.await.unwrap().is_err(), "deleted by what was seen before");
    assert_eq!(std::fs::read(&path).unwrap(), vec![7; 1 << 20], "not Phantom's to trash");
}

/// A drive whose folder answers while its files don't has every torrent's look stuck. With a hundred torrents only so
/// many go on at a time ([`drives::LOOKS`]), each on a thread; a command there gets its look beside them, and nothing
/// elsewhere waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_hundred_torrents_on_a_hung_drive_have_few_looks_at_a_time_and_hold_up_nothing_elsewhere() {
    const TORRENTS: u64 = 100;
    let dir = temp();
    let engine = engine(dir.path()).await;
    let elsewhere = add(&engine, &dir.path().join("other"), complete_torrent_in(dir.path(), "other", 7).await, false).await.unwrap().id;
    let downloads = dir.path().join("downloads");
    let one = add(&engine, &downloads, torrent_file("one"), true).await.unwrap().id;
    engine.stop().await;
    let data = dir.path().join("data");
    let super::super::store::Loaded { store, mut records, .. } =
        super::super::store::Store::load(&data, &super::super::session_folder(&data)).unwrap();
    let like = records.iter().find(|r| r.id == one).unwrap().clone();
    for n in 1..TORRENTS {
        let AddSource::TorrentFile(torrent) = torrent_file(&format!("t{n}")) else { unreachable!() };
        let mut record = like.clone();
        record.id = 1000 + n;
        record.info_hash = librqbit::torrent_from_bytes(&torrent).unwrap().info_hash.as_string();
        record.info = Some(super::super::store::Info::parse(&torrent).unwrap());
        records.push(record);
    }
    // The start itself asks the drive for the files of the others (`checks_at_start`), and finds it silent.
    for record in records.iter_mut().filter(|r| r.id != elsewhere) {
        let super::super::store::RecordPhase::Whole { unchecked, .. } = &mut record.phase else { unreachable!() };
        *unchecked = true;
    }
    store.save(&records).unwrap();
    drop(store);

    // None gives up its turn while the test runs, and a machine that's busy for a while is no silent drive.
    let drive = drives::silence(&downloads, Patience { wait: Duration::from_secs(10), unavailable_after: Duration::from_secs(120) });
    drive.folder_answers();
    let engine = self::engine(dir.path()).await;
    until_actor(&engine, "every one waits for its look", |a| a.torrents.values().filter(|t| t.looks()).count() as u64 == TORRENTS).await;
    assert_eq!(drive.held(), drives::LOOKS, "looks under way");
    engine.command(elsewhere, TorrentCommand::Pause).await.unwrap();
    let mut deleted = tokio::spawn(engine.command_later(one, TorrentCommand::Delete));
    if !eventually(20, || drive.held() == drives::LOOKS + 1).await {
        let answer = tokio::time::timeout(Duration::ZERO, &mut deleted).await;
        panic!("no look for the command: {} held, waited {:?}, the Delete {answer:?}", drive.held(), drive.who_waited());
    }
    assert_eq!(drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    engine.stop().await;
    let _ = deleted.await.unwrap();
}

/// A torrent that seeds, on a drive whose folder answers and nothing in it does, from now on.
async fn hung(engine: &Engine, dir: &Path) -> (u64, Silence) {
    let downloads = dir.join("downloads");
    let id = add(engine, &downloads, complete_torrent_in(dir, "downloads", 7).await, false).await.unwrap().id;
    wait_for(engine, id, Status::Seeding).await;
    settled(engine).await;
    (id, hangs(&downloads))
}

/// Silent for a second is unavailable.
fn hangs(downloads: &Path) -> Silence {
    let drive = drives::silence(downloads, Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(1) });
    drive.folder_answers();
    drive
}

/// A command whose look its drive never answers is refused, and what's behind it goes on.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_whose_look_hangs_is_refused_and_those_behind_it_go_on() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let (id, _drive) = hung(&engine, dir.path()).await;
    let commands = [TorrentCommand::Check, TorrentCommand::Pause, TorrentCommand::Remove];
    let mut answers = commands.map(|command| Box::pin(engine.command_later(id, command)));
    // Each sent as it's first asked for: in this order.
    for answer in &mut answers {
        assert!(unanswered(answer).await);
    }
    let [check, pause, remove] = answers.map(|answer| tokio::time::timeout(Duration::from_secs(15), answer));
    let check = check.await.expect("the Check waits for good");
    assert!(format!("{check:?}").contains("DestinationUnavailable"), "{check:?}");
    pause.await.expect("the Pause waits for good").unwrap();
    remove.await.expect("the Remove waits for good").unwrap();
    engine.stop().await;
}

/// Looks that hang don't keep their turns: once another drive is there, it's looked at.
#[tokio::test(flavor = "multi_thread")]
async fn a_healthy_drive_in_place_of_a_hung_one_is_looked_at() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let mut ids = Vec::new();
    for n in 0..=drives::LOOKS {
        ids.push(add(&engine, &downloads, torrent_file(&format!("t{n}")), true).await.unwrap().id);
    }
    settled(&engine).await;
    let drive = hangs(&downloads);
    let last = ids.pop().unwrap();
    let hung: Vec<_> = ids.iter().map(|id| tokio::spawn(engine.command_later(*id, TorrentCommand::Check))).collect();
    assert!(eventually(20, || drive.held() >= drives::LOOKS).await);
    drive.swapped();
    let check = tokio::time::timeout(Duration::from_secs(15), engine.command(last, TorrentCommand::Check)).await;
    check.expect("the hung looks have every turn").unwrap();
    drop((drive, hung));
    engine.stop().await;
}

/// The drive hangs as a Move to Trash has moved its file: that's over, and so are a Pause behind it and a stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_move_to_trash_whose_drive_hangs_once_its_file_went_ends_and_holds_up_no_stop() {
    side_by_side(2, [false, true], |stops| async move {
        let dir = temp();
        let gate = super::super::trash::Gate::default();
        let _opens = OpensTrash(gate.clone());
        let engine = engine_with(dir.path(), SIZE_CHECK_EVERY, Default::default(), gate.clone()).await;
        let downloads = dir.path().join("downloads");
        let id = add(&engine, &downloads, complete_torrent_in(dir.path(), "downloads", 7).await, false).await.unwrap().id;
        wait_for(&engine, id, Status::Seeding).await;
        settled(&engine).await;
        super::super::trash::hold(&gate, true);
        let trashing = tokio::spawn(engine.command_later(id, TorrentCommand::TrashFiles { files: vec![0] }));
        held_at_the_gate(&gate).await;
        let drive = drives::silence(&downloads, Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(1) });
        let pause = tokio::spawn(engine.command_later(id, TorrentCommand::Pause));
        super::super::trash::hold(&gate, false);
        if stops {
            assert!(eventually(20, || drive.waiting()).await);
            tokio::time::timeout(Duration::from_secs(15), engine.stop()).await.expect("the stop waits for good");
        }
        let answers = tokio::time::timeout(Duration::from_secs(15), async { (trashing.await.unwrap(), pause.await.unwrap()) }).await;
        let (trashed, _) = answers.expect("they wait for good");
        trashed.unwrap();
        drop(drive);
        if !stops {
            engine.stop().await;
        }
    })
    .await;
}

/// A Cancel check decides nothing on the files: it waits for no look at them.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_check_waits_for_no_look() {
    let dir = temp();
    let gate = Arc::new(super::super::files::Gate::default());
    let engine = engine_gated(dir.path(), &gate).await;
    let _opens = Opens(gate.clone());
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent_in(dir.path(), "downloads", 7).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    gate.hold(true);
    engine.command(id, TorrentCommand::Check).await.unwrap();
    wait_for(&engine, id, Status::Checking).await;
    let drive = drives::silence(&downloads, Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(120) });
    drive.folder_answers();
    let cancel = tokio::time::timeout(Duration::from_secs(15), engine.command(id, TorrentCommand::CancelCheck)).await;
    cancel.expect("it waits for a look").unwrap();
    drop(drive);
    gate.hold(false);
    engine.stop().await;
}

/// A look as the engine stops comes too late, and the drive answers again right after: the step is refused, not run on
/// what was seen before.
#[tokio::test(flavor = "multi_thread")]
async fn a_step_whose_look_came_too_late_in_a_stop_is_refused_though_the_drive_answers_by_then() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent_in(dir.path(), "downloads", 7).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    settled(&engine).await;
    let drive = drives::silence(&downloads, PATIENCE);
    drive.folder_answers();
    let check = tokio::spawn(engine.command_later(id, TorrentCommand::Check));
    until_actor(&engine, "the Check waits for its look", move |a| a.awaits_look(id)).await;
    let late = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let came = late.clone();
    let answers_again = move || {
        came.store(true, std::sync::atomic::Ordering::SeqCst);
        drop(drive);
        while drives::ask(&downloads, || ()).is_err() {
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    engine.inspect(move |a| a.hooks.late_look = Some(Box::new(answers_again))).await;
    engine.stop().await;
    let answer = check.await.unwrap();
    assert!(late.load(std::sync::atomic::Ordering::SeqCst), "the look came in time");
    assert!(format!("{answer:?}").contains("DestinationUnavailable"), "{answer:?}");
}

/// A torrent whose files hang, on a drive that answers for the rest, has one look stuck, however long it takes, and leaves
/// the others their turns. A command on it is refused at once, and it's looked at again once that look is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_whose_files_hang_has_one_look_stuck_and_is_looked_at_once_thats_over() {
    let dir = temp();
    let engine = engine(dir.path()).await;
    let downloads = dir.path().join("downloads");
    let id = add(&engine, &downloads, complete_torrent_in(dir.path(), "downloads", 7).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    // Its files closed: closing one would hang the drive's own thread.
    engine.command(id, TorrentCommand::Pause).await.unwrap();
    settled(&engine).await;
    let was = find(&engine, id).await.status;
    let files = drives::silence(&downloads.join("pack"), drives::PATIENCE);
    let drive = drives::silence(&downloads, Patience { wait: Duration::from_millis(500), unavailable_after: Duration::from_secs(1) });
    drive.answers(true);
    until(&engine, id, |status| matches!(status, Status::DestinationUnavailable { .. })).await;
    size_checks(&engine, 5).await;
    assert_eq!(files.held(), 1, "looks of it stuck");
    let check = tokio::time::timeout(Duration::from_secs(15), engine.command(id, TorrentCommand::Check)).await;
    let check = check.expect("the Check waits for good");
    assert!(format!("{check:?}").contains("DestinationUnavailable"), "{check:?}");
    assert_eq!(files.held(), 1, "looks of it stuck");
    drop(files);
    wait_for(&engine, id, was).await;
    engine.stop().await;
}
