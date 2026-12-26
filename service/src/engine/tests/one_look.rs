//! #1407: a torrent's files are looked at by a job, for as long as it takes. A drive that answers slowly holds up
//! only the torrent looked at, and is no silent one.

use super::super::drives::{self, Patience, Silence};
use super::*;

/// At [`SLOW`] each, more than the drive is waited for (`drives::PATIENCE`) in one look.
const FILES: usize = 1500;
const SLOW: Duration = Duration::from_millis(2);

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

    /// Waits until `more` files were looked at from now.
    async fn looks(&self, more: usize) {
        let from = self.drive.looks();
        assert!(eventually(20, || self.drive.looks() >= from + more).await, "nothing looks at its files");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_deleted_among_many_on_a_slow_drive_is_noticed_and_holds_up_no_other_torrent() {
    let dir = temp();
    let slow = slow(dir.path(), drives::PATIENCE).await;
    std::fs::remove_file(slow.path(7).await).unwrap();
    slow.looks(1).await;
    let looks = slow.drive.looks();
    slow.engine.command(slow.elsewhere, TorrentCommand::Pause).await.unwrap();
    assert!(slow.drive.looks() - looks < FILES / 2, "the Pause waited for the look");
    wait_for(&slow.engine, slow.id, Status::MissingFiles).await;
    assert_eq!(slow.drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    slow.engine.stop().await;
}

/// A look already past a file deleted by hand doesn't answer for the command right behind the change.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_behind_a_change_by_hand_waits_for_a_look_begun_after_it() {
    let dir = temp();
    let slow = slow(dir.path(), drives::PATIENCE).await;
    slow.engine.command(slow.id, TorrentCommand::Pause).await.unwrap();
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
    let slow = slow(dir.path(), drives::PATIENCE).await;
    slow.engine.command(slow.id, TorrentCommand::Pause).await.unwrap();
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
    let looks = slow.looks_until_gone(TorrentCommand::TrashFiles { files: vec![0] }, &slow.path(0).await).await;
    news.abort();
    assert!(looks < 2 * FILES, "{looks} files looked at before it began");
    slow.engine.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_answers_slowly_but_steadily_is_never_unavailable() {
    let dir = temp();
    // A look takes three times as long as a silent drive has.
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
    let slow = slow(dir.path(), drives::PATIENCE).await;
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

/// A drive whose folder answers while its files don't has every torrent's look stuck. With a thousand torrents only so
/// many go on at a time ([`drives::LOOKS`]), each on a thread; a command there gets its look beside them, and nothing
/// elsewhere waits.
#[tokio::test(flavor = "multi_thread")]
async fn a_thousand_torrents_on_a_hung_drive_have_few_looks_at_a_time_and_hold_up_nothing_elsewhere() {
    const TORRENTS: u64 = 1000;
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

    let drive = drives::silence(&downloads, drives::PATIENCE);
    drive.folder_answers();
    let engine = self::engine(dir.path()).await;
    until_actor(&engine, "every one waits for its look", |a| a.torrents.values().filter(|t| t.looks()).count() as u64 == TORRENTS).await;
    assert_eq!(drive.held(), drives::LOOKS, "looks under way");
    let asked = std::time::Instant::now();
    engine.command(elsewhere, TorrentCommand::Pause).await.unwrap();
    assert!(asked.elapsed() < drives::PATIENCE.wait, "held up {:?}", asked.elapsed());
    let deleted = tokio::spawn(engine.command_later(one, TorrentCommand::Delete));
    assert!(eventually(20, || drive.held() == drives::LOOKS + 1).await, "the command's look waits behind the others");
    assert_eq!(drive.who_waited(), Vec::<String>::new(), "the engine waited for the drive");
    engine.stop().await;
    let _ = deleted.await.unwrap();
}
