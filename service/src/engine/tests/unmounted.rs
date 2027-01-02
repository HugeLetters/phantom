//! A mount point nothing is mounted at, its folder an empty one of the disk above (Linux: `/mnt/nas`). The mounts
//! are pretended (`platform::pretend`).

use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::SeqCst;

use proto::{Action, Priority, Unavailable};

use super::super::drives;
use super::super::files::{At, Factory};
use super::moving::move_to;
use super::*;
use crate::platform::{Pretend, pretend};

/// A drive that stays a folder when it's out.
struct Nas {
    at: PathBuf,
    mounts: Pretend,
}

impl Nas {
    /// Plugged in at `at`.
    fn new(at: PathBuf) -> Self {
        std::fs::create_dir_all(&at).unwrap();
        let nas = Self { mounts: pretend(at.parent().unwrap()), at };
        nas.mounts.set(&[&nas.at], &[&nas.at]);
        nas
    }

    fn unplug(&self) {
        self.mounts.set(&[], &[&self.at]);
        take_away(&self.at);
        std::fs::create_dir(&self.at).unwrap();
    }

    /// Plugs it in again. Nothing was made in its place.
    fn plug(&self) {
        std::fs::remove_dir(&self.at).expect("the empty folder stayed empty");
        bring_back(&self.at);
        self.mounts.set(&[&self.at], &[&self.at]);
    }

    fn out(&self) -> Unavailable {
        Unavailable::DriveNotConnected { name: self.at.file_name().unwrap().to_string_lossy().into_owned() }
    }
}

/// With the drive out its torrents are Destination unavailable, not Missing files: none downloads into the empty
/// folder, nothing can be asked of them, and they come back as they were. After a restart too.
#[tokio::test(flavor = "multi_thread")]
async fn the_empty_folder_of_a_drive_thats_out_isnt_taken_for_the_drive() {
    let dir = temp();
    let nas = Nas::new(dir.path().join("downloads"));
    let mut engine = engine(dir.path()).await;
    let whole = add(&engine, &nas.at, complete_torrent(dir.path()).await, false).await.unwrap().id;
    wait_for(&engine, whole, Status::Seeding).await;
    let off = index_of(&engine, whole, "c.bin").await;
    engine.command(whole, TorrentCommand::SetPriority { files: vec![off], priority: Priority::Off }).await.unwrap();
    // Never ran: it has no file to miss.
    let new = add(&engine, &nas.at, torrent_file("new.bin"), true).await.unwrap().id;
    wait_for(&engine, new, Status::Paused).await;
    let before = files_on(&engine, whole).await;

    for restart in [false, true] {
        if restart {
            engine.stop().await;
        }
        nas.unplug();
        if restart {
            engine = super::engine(dir.path()).await;
        }
        let out = Status::DestinationUnavailable { reason: nas.out() };
        for id in [whole, new] {
            wait_for(&engine, id, out.clone()).await;
            for (action, command) in [
                (Action::Resume, TorrentCommand::Resume),
                (Action::Delete, TorrentCommand::Delete),
                (Action::Move, move_to(&elsewhere(dir.path()))),
            ] {
                let refused = refusal(engine.command(id, command).await);
                assert_eq!(refused, (id, TorrentRefusal::DestinationUnavailable { action, reason: nas.out() }));
            }
        }
        assert_eq!(Destination::parse(AbsolutePath::new(&nas.at).unwrap()), Err(nas.out()), "nothing is added there");
        settled(&engine).await;
        assert_eq!(std::fs::read_dir(&nas.at).unwrap().count(), 0, "nothing was made in the empty folder");

        nas.plug();
        wait_for(&engine, whole, Status::Seeding).await;
        wait_for(&engine, new, Status::Paused).await;
        assert_eq!(files_on(&engine, whole).await, before, "as it was, the file set Off too");
    }
    engine.stop().await;
}

/// A drive that goes within a slice of a grant, leaving its empty folder: the torrent stops with that slice, as with
/// one found away before it (#1655). What the slice made by then stays in the folder.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_goes_as_files_are_made_stops_the_torrent() {
    let dir = temp();
    let nas = Arc::new(Nas::new(dir.path().join("downloads")));
    let armed = Arc::new(AtomicBool::new(false));
    let (drive, is_armed) = (nas.clone(), armed.clone());
    let hook = move |now| {
        if now == At::Making && is_armed.swap(false, SeqCst) {
            drive.unplug();
        }
    };
    let factory = Factory::new(Arc::new(super::super::files::init_in)).with_hook(Arc::new(hook));
    let engine = engine_factory(dir.path(), factory).await;
    let id = add(&engine, &nas.at, multi_file_torrent(&["a.bin", "b.bin"]), true).await.unwrap().id;
    wait_for(&engine, id, Status::Paused).await;
    // Every file in one slice.
    engine.inspect(|a| a.hooks.slice = Some(Duration::from_secs(60))).await;
    armed.store(true, SeqCst);
    engine.command(id, TorrentCommand::Resume).await.unwrap();
    wait_for(&engine, id, Status::DestinationUnavailable { reason: nas.out() }).await;
    settled(&engine).await;
    assert_eq!(engine.inspect(move |a| a.torrents[&id].started).await, 0, "it never ran");
    engine.stop().await;
}

/// The drive, not each destination on it, is what stops answering (#835) and what librqbit's limits are for (#1135).
#[test]
fn destinations_on_a_drive_share_it_wherever_its_mounted() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().canonicalize().unwrap();
    let (nas, other) = (dir.join("nas"), dir.join("other"));
    let mounts = pretend(&dir);
    for mounted in [&[nas.as_path()][..], &[]] {
        mounts.set(mounted, &[&nas]);
        assert_eq!(drives::name(&nas.join("films")), drives::name(&nas.join("music")));
        assert_ne!(drives::name(&nas.join("films")), drives::name(&other));
    }
    let patience = drives::Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) };
    let _stall = drives::silence(&nas, patience);
    let on = nas.clone();
    assert!(drives::ask(&nas.join("films"), move || drives::wait_if_silenced(&on)).is_err(), "silent");
    assert!(drives::ask(&nas.join("music"), || ()).is_err(), "and so for every folder on it");
    assert!(drives::ask(&other, || ()).is_ok());
}

/// A seeding torrent on `downloads`, the engine stopped: what a restart starts from.
async fn stopped_seeding(dir: &Path, downloads: &Path) -> u64 {
    let engine = engine(dir).await;
    let id = add(&engine, downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
    id
}

/// An Unchecked torrent, the service stopped: its first check is Phantom's own, and cancelled, it's Unchecked (rule 5).
async fn stopped_unchecked(dir: &Path, downloads: &Path) -> u64 {
    let gate = Arc::new(super::super::files::Gate::default());
    let _opens = super::Opens(gate.clone());
    let engine = super::engine_gated(dir, &gate).await;
    gate.hold(true);
    let id = add(&engine, downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(&engine, id, Status::Checking).await;
    engine.command(id, TorrentCommand::CancelCheck).await.unwrap();
    gate.hold(false);
    wait_for(&engine, id, Status::Unchecked).await;
    engine.stop().await;
    id
}

/// A drive that hasn't answered as the service starts (#1267, the first read of ~/Downloads after a new build can
/// take seconds) doesn't hold the start up: it's up while the drive is silent, and the torrent shows Waiting for
/// drive, never Destination unavailable, kept away from its files, until the drive answers: then it goes on as it
/// was.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_slow_to_answer_at_start_is_waited_for_not_waited_on() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = stopped_seeding(dir.path(), &downloads).await;
    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) };
    let silence = drives::silence(&downloads, patience);
    // Up while the drive is still stuck on the first question.
    let engine = super::engine(dir.path()).await;
    assert!(silence.waiting(), "the drive hadn't answered when the start was over");
    until(&engine, id, |s| {
        assert!(!matches!(s, Status::DestinationUnavailable { .. }), "{s:?}");
        *s == Status::WaitingForDrive
    })
    .await;
    // Looked at again and again, it's still waited for.
    size_checks(&engine, 3).await;
    assert_eq!(find(&engine, id).await.status, Status::WaitingForDrive);
    assert_eq!(
        refusal(engine.command(id, TorrentCommand::Resume).await),
        (id, TorrentRefusal::DestinationUnavailable { action: Action::Resume, reason: Unavailable::WaitingForDrive })
    );
    silence.answers(true);
    until(&engine, id, |s| {
        assert!(!matches!(s, Status::DestinationUnavailable { .. }), "{s:?}");
        *s == Status::Seeding
    })
    .await;
    engine.stop().await;
}

/// #1922: an Unchecked torrent whose drive is slow to answer at a start is Unchecked once it answers, not checked
/// unasked, and still so at the next start.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_torrent_stays_so_past_a_drive_slow_to_answer_at_start() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = stopped_unchecked(dir.path(), &downloads).await;

    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) };
    let silence = drives::silence(&downloads, patience);
    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::WaitingForDrive).await;
    assert_eq!(
        refusal(engine.command(id, TorrentCommand::Resume).await),
        (id, TorrentRefusal::DestinationUnavailable { action: Action::Resume, reason: Unavailable::WaitingForDrive })
    );
    silence.answers(true);
    until(&engine, id, |s| {
        assert!(*s != Status::Checking, "checked unasked");
        *s == Status::Unchecked
    })
    .await;
    settled(&engine).await;
    assert_eq!(find(&engine, id).await.status, Status::Unchecked);
    engine.stop().await;

    let engine = super::engine(dir.path()).await;
    wait_for(&engine, id, Status::Unchecked).await;
    engine.stop().await;
}

/// #1922: an Unchecked torrent shown as Waiting for drive leaves it as soon. Its phase stays Unchecked meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn an_unchecked_torrent_leaves_waiting_for_drive_as_its_drive_answers() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = stopped_unchecked(dir.path(), &downloads).await;
    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) };
    let silence = drives::silence(&downloads, patience);
    let engine =
        engine_polling(dir.path(), HOUR, HOUR, super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default()))
            .await;
    wait_for(&engine, id, Status::WaitingForDrive).await;
    // The start's own size checks are over: one still waiting on the drive would end as it answers.
    until_actor(&engine, "the first size check", |a| a.size_checks >= 1).await;
    // The watcher sees the drive's own read as a change on some platforms, and would size-check it: not here.
    engine.inspect(|a| a.stop_watching()).await;
    let answered = std::time::Instant::now();
    silence.answers(true);
    wait_for(&engine, id, Status::Unchecked).await;
    let took = answered.elapsed();
    assert!(took < Duration::from_secs(3), "it left Waiting for drive {took:?} after the drive answered");
    engine.stop().await;
}

const HOUR: Duration = Duration::from_secs(3600);

/// The torrent leaves Waiting for drive as the drive answers, not at the next size check or poll (here an hour away),
/// and with no watcher to notice it.
#[tokio::test(flavor = "multi_thread")]
async fn a_torrent_leaves_waiting_for_drive_as_its_drive_answers() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = stopped_seeding(dir.path(), &downloads).await;
    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_secs(60) };
    let silence = drives::silence(&downloads, patience);
    let engine =
        engine_polling(dir.path(), HOUR, HOUR, super::super::trash::into(dir.path().join("trash"), Default::default(), Default::default()))
            .await;
    wait_for(&engine, id, Status::WaitingForDrive).await;
    // The start's own size checks are over: one still waiting on the drive would end as it answers.
    until_actor(&engine, "the first size check", |a| a.size_checks >= 1).await;
    // The watcher sees the drive's own read as a change on some platforms, and would size-check it: not here.
    engine.inspect(|a| a.stop_watching()).await;
    let answered = std::time::Instant::now();
    silence.answers(true);
    wait_for(&engine, id, Status::Seeding).await;
    let took = answered.elapsed();
    assert!(took < Duration::from_secs(3), "it left Waiting for drive {took:?} after the drive answered");
    engine.stop().await;
}

/// A drive silent for the whole of rule 3's limit isn't waited for any more: its torrent is Destination
/// unavailable (*Can't open the folder*), and comes back as it was once the drive answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_silent_past_the_limit_at_start_ends_as_destination_unavailable() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let id = stopped_seeding(dir.path(), &downloads).await;
    let patience = drives::Patience { wait: Duration::from_millis(200), unavailable_after: Duration::from_millis(600) };
    let silence = drives::silence(&downloads, patience);
    let engine = super::engine(dir.path()).await;
    let path = AbsolutePath::new(&downloads).unwrap();
    let gone = Status::DestinationUnavailable { reason: Unavailable::CantOpen { path } };
    until(&engine, id, |s| *s == Status::WaitingForDrive || *s == gone).await;
    wait_for(&engine, id, gone).await;
    silence.answers(true);
    wait_for(&engine, id, Status::Seeding).await;
    engine.stop().await;
}
