//! The drive watch's news (ADR 0017): it asks for a look at the torrents there, and starts nothing itself.

use proto::Unavailable;

use super::super::drive_watch::News;
use super::*;

const HOUR: Duration = Duration::from_secs(3600);

/// An engine that looks at files by itself but once an hour, with no file watcher: what else notices a drive is the
/// drive watch.
async fn watched_alone(dir: &Path) -> Engine {
    let trash = super::super::trash::into(dir.join("trash"), Default::default(), Default::default());
    let engine = engine_polling(dir, HOUR, super::super::POLL_EVERY, trash).await;
    until_actor(&engine, "the first size check", |a| a.size_checks >= 1).await;
    engine.inspect(|a| a.stop_watching()).await;
    engine
}

/// Seeds a torrent in `downloads`, which the drive watch has found there: from now on it tells only of a change.
async fn seeding(engine: &Engine, dir: &Path, downloads: &Path) -> u64 {
    let id = add(engine, downloads, complete_torrent(dir).await, false).await.unwrap().id;
    wait_for(engine, id, Status::Seeding).await;
    let there = News { folder: AbsolutePath::new(downloads).unwrap(), unavailable: None };
    until_actor(engine, "the watch found it there", move |a| a.hooks.news.last() == Some(&there)).await;
    until_actor(engine, "every look is over", move |a| !a.torrents[&id].looks()).await;
    id
}

fn away(folder: &Path) -> Unavailable {
    Unavailable::FolderMissing { path: AbsolutePath::new(folder).unwrap() }
}

/// How many looks were asked for, and how many times torrent `id` was started.
async fn asked(engine: &Engine, id: u64) -> (u64, usize) {
    engine.inspect(move |a| (a.looked.load(std::sync::atomic::Ordering::SeqCst), a.torrents[&id].started as usize)).await
}

/// A drive that goes, and comes back, shows on its torrent and in Settings with no size check due.
#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_goes_and_comes_back_shows_between_size_checks() {
    let dir = temp_taken_out();
    let downloads = dir.path().join("downloads");
    let engine = watched_alone(dir.path()).await;
    let id = seeding(&engine, dir.path(), &downloads).await;
    engine.set_default_destination(Some(AbsolutePath::new(&downloads).unwrap())).await;
    let checks = engine.inspect(|a| a.size_checks).await;
    for _ in 0..2 {
        take_away(&downloads);
        wait_for(&engine, id, Status::DestinationUnavailable { reason: away(&downloads) }).await;
        assert!(eventually(10, || engine.default_unavailable() == Some(away(&downloads))).await);
        bring_back(&downloads);
        wait_for(&engine, id, Status::Seeding).await;
        assert!(eventually(10, || engine.default_unavailable().is_none()).await);
    }
    assert_eq!(engine.inspect(|a| a.size_checks).await, checks, "no size check was due");
    engine.stop().await;
}

/// News of what the list says already asks for no look, and none of another folder. News that lies asks for one, which
/// finds the torrent as it was: it isn't stopped.
#[tokio::test(flavor = "multi_thread")]
async fn only_news_of_something_else_than_the_list_says_asks_for_a_look() {
    let dir = temp();
    let downloads = dir.path().join("downloads");
    let engine = watched_alone(dir.path()).await;
    let id = seeding(&engine, dir.path(), &downloads).await;
    let folder = AbsolutePath::new(&downloads).unwrap();
    let elsewhere = AbsolutePath::new(dir.path().join("elsewhere")).unwrap();
    let before = asked(&engine, id).await;
    engine.tell(News { folder: folder.clone(), unavailable: None }).await;
    engine.tell(News { folder: elsewhere.clone(), unavailable: Some(away(&elsewhere)) }).await;
    assert_eq!(asked(&engine, id).await, before, "nothing new, and nothing of this torrent");
    engine.tell(News { folder: folder.clone(), unavailable: Some(away(&downloads)) }).await;
    assert_eq!(asked(&engine, id).await, (before.0 + 1, before.1), "one look");
    until_actor(&engine, "the look is over", move |a| !a.torrents[&id].looks()).await;
    assert_eq!(find(&engine, id).await.status, Status::Seeding, "the look found its files");
    engine.stop().await;
}

/// News that a drive is back while it isn't starts nothing, and nothing is made where the drive was. The torrent goes on
/// once the drive is there, a file of the person's put there meanwhile untouched (rule 10).
#[tokio::test(flavor = "multi_thread")]
async fn news_that_a_drive_is_back_starts_nothing_by_itself() {
    let dir = temp_taken_out();
    let downloads = dir.path().join("downloads");
    let engine = watched_alone(dir.path()).await;
    let id = seeding(&engine, dir.path(), &downloads).await;
    let paths = engine.inspect(move |a| a.torrents[&id].record.paths()).await;
    take_away(&downloads);
    let out = Status::DestinationUnavailable { reason: away(&downloads) };
    wait_for(&engine, id, out.clone()).await;
    let before = asked(&engine, id).await;
    for told in 1..=5 {
        engine.tell(News { folder: AbsolutePath::new(&downloads).unwrap(), unavailable: None }).await;
        until_actor(&engine, "the look it asked for is over", move |a| !a.torrents[&id].looks()).await;
        assert_eq!(asked(&engine, id).await, (before.0 + told, before.1), "a look each, and no start");
        assert_eq!(find(&engine, id).await.status, out, "it's still away");
        assert!(!downloads.exists(), "nothing is made where the drive was");
    }
    bring_back(&downloads);
    let length = std::fs::metadata(&paths[0]).unwrap().len() as usize;
    std::fs::remove_file(&paths[0]).unwrap();
    std::fs::write(&paths[0], vec![7; length]).unwrap();
    wait_for(&engine, id, Status::FilesDontMatch).await;
    assert_eq!(std::fs::read(&paths[0]).unwrap(), vec![7; length], "the person's");
    engine.stop().await;
}

/// The system tells of a real drive ejected and back: the watch says so with its next poll hours away.
// macOS and Windows: the disk is an image `hdiutil` or `diskpart` makes. Linux's events have a test of their own (`mounts`).
#[cfg(any(target_os = "macos", windows))]
#[tokio::test(flavor = "multi_thread")]
async fn a_drives_eject_and_return_are_told_of_by_the_systems_events() {
    let dir = temp();
    #[cfg(target_os = "macos")]
    let Some(disk) = SmallDisk::new(dir.path()) else { return };
    #[cfg(windows)]
    let disk = crate::platform::VirtualDisk::new(dir.path(), 'V');
    let films = AbsolutePath::new(disk.mount.join("films")).unwrap();
    std::fs::create_dir(&films).unwrap();
    let (tells, mut told) = tokio::sync::mpsc::unbounded_channel();
    let mounts = crate::platform::mounts().expect("the system tells");
    let watch = super::super::drive_watch::DriveWatch::start(HOUR, Some(mounts), move |news| tells.send(news).is_ok());
    watch.want(BTreeSet::from([films.clone()]));
    let mut says = async |there: bool| {
        let news = async { while told.recv().await.expect("it watches").unavailable.is_none() != there {} };
        tokio::time::timeout(Duration::from_secs(20), news).await.unwrap_or_else(|_| panic!("never told, there: {there}"));
    };
    says(true).await;
    for _ in 0..2 {
        #[cfg(target_os = "macos")]
        if disk.eject().is_none() {
            return;
        }
        #[cfg(windows)]
        disk.eject();
        let gone = std::time::Instant::now();
        says(false).await;
        eprintln!("told {:?} after the eject", gone.elapsed());
        #[cfg(target_os = "macos")]
        if disk.back().is_none() {
            return;
        }
        #[cfg(windows)]
        disk.back();
        let back = std::time::Instant::now();
        says(true).await;
        eprintln!("told {:?} after its return", back.elapsed());
    }
}
