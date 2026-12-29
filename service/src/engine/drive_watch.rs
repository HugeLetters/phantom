//! The drive watch (ADR 0017): the one place that asks over and over whether the destinations, and the default
//! destination, can be reached. It tells the engine when an answer changes, and what it tells is news: a reason to look
//! at a torrent's files, never leave to start or write anything.
//!
//! It asks every folder at once when something was mounted or unmounted ([`crate::platform::mounts`]), and at each poll, each
//! on its drive's own thread ([`drives::feel`]), so it waits for none. An event only has it ask: one that's false, late,
//! doubled or lost costs a question, or the wait for the next poll. The poll finds what no event tells: a drive that stops
//! answering, a server that went, a permission, a folder deleted by hand. It's [`COVERED`] times slower where events come.
//!
//! A drive that doesn't answer is told of as soon as it has been silent for
//! [`Patience::unavailable_after`](drives::Patience), as a folder that can't be opened; a shorter silence is told to nobody.
//! Sleep doesn't count as silence, nor for the poll: the system's clock stands still in it (`Instant`). With nothing to
//! watch, nothing ticks, whatever is mounted.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use proto::{AbsolutePath, Unavailable};
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use super::drives;

/// Whether `folder` could be reached a moment ago, or why not. Old by the time it's read: a reason to look, never leave
/// to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub folder: AbsolutePath,
    pub unavailable: Option<Unavailable>,
}

/// How many times slower it polls while mounts and unmounts are told of: every 2 s, not 500 ms (the user, 2026-12-28).
const COVERED: u32 = 4;

/// How long after an event it asks again for the next at the earliest: many at once (a disk of many volumes, a container)
/// cost ten questions a second at most.
const APART: Duration = Duration::from_millis(100);

/// Ends when dropped.
pub struct DriveWatch {
    watched: Arc<Mutex<Watched>>,
    wakes: Arc<Notify>,
    polls: JoinHandle<()>,
}

struct Watched {
    /// What was last told of each folder: none if nothing was.
    folders: BTreeMap<AbsolutePath, Option<Option<Unavailable>>>,
    tell: Box<dyn Fn(News) -> bool + Send>,
}

impl DriveWatch {
    /// Asks every `every`, or [`COVERED`] times less often while `mounts` moves whenever something was mounted or unmounted:
    /// `None`, or its sender gone, nothing says so. `tell` says whether the news was taken; what wasn't is told again. It
    /// mustn't block.
    pub fn start(every: Duration, mut mounts: Option<watch::Receiver<()>>, tell: impl Fn(News) -> bool + Send + 'static) -> Self {
        let watched = Arc::new(Mutex::new(Watched { folders: BTreeMap::new(), tell: Box::new(tell) }));
        let wakes = Arc::new(Notify::new());
        let (asked, woken) = (watched.clone(), wakes.clone());
        let polls = tokio::spawn(async move {
            let polling = |every| {
                let mut poll = tokio::time::interval(every);
                poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                poll
            };
            let mut poll = polling(if mounts.is_some() { every * COVERED } else { every });
            // When the next event is heard, and when a drive will have been silent for too long.
            let (mut hears, mut overdue) = (tokio::time::Instant::now(), None);
            loop {
                let idle = asked.lock().unwrap().folders.is_empty();
                tokio::select! {
                    _ = poll.tick(), if !idle => {}
                    // The next poll is a period away.
                    () = woken.notified() => poll.reset(),
                    // The poll keeps its pace: however many events come, it isn't put off.
                    more = moved(&mut mounts, hears), if !idle => {
                        hears = tokio::time::Instant::now() + APART;
                        if !more {
                            mounts = None;
                            poll = polling(every);
                        }
                    }
                    () = until(overdue), if !idle => {}
                }
                overdue = ask(&asked);
            }
        });
        Self { watched, wakes, polls }
    }

    /// The folders to watch from now on. One that's new here is asked of at once, and told of anew.
    pub fn want(&self, folders: BTreeSet<AbsolutePath>) {
        let mut watched = self.watched.lock().unwrap();
        if watched.folders.keys().eq(&folders) {
            return;
        }
        let mut told = std::mem::take(&mut watched.folders);
        watched.folders = folders.into_iter().map(|folder| (folder.clone(), told.remove(&folder).flatten())).collect();
        self.wakes.notify_one();
    }
}

impl Drop for DriveWatch {
    fn drop(&mut self) {
        self.polls.abort();
        // What a drive still answers is told to nobody.
        self.watched.lock().unwrap().folders.clear();
    }
}

/// Something was mounted or unmounted since it last said so, `hears` past; false once nothing will say so any more. Never
/// with none.
async fn moved(mounts: &mut Option<watch::Receiver<()>>, hears: tokio::time::Instant) -> bool {
    let Some(mounts) = mounts else { return std::future::pending().await };
    tokio::time::sleep_until(hears).await;
    mounts.changed().await.is_ok()
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

/// Asks of every folder, and tells of those whose drive has been silent for too long. When the next will have been, if one is
/// silent.
fn ask(watched: &Arc<Mutex<Watched>>) -> Option<Instant> {
    let folders: Vec<AbsolutePath> = watched.lock().unwrap().folders.keys().cloned().collect();
    let mut overdue: Option<Instant> = None;
    for folder in folders {
        let (tells, of) = (watched.clone(), folder.clone());
        drives::feel(&folder, move |found| tells.lock().unwrap().say(&of, found));
        // Under the lock an answer is told by, so that one is never followed by the silence it ended.
        let mut watched = watched.lock().unwrap();
        match drives::silent(&folder) {
            Some(silent) if silent.unavailable() => watched.say(&folder, Some(Unavailable::CantOpen { path: folder.clone() })),
            Some(silent) => overdue = overdue.into_iter().chain([silent.unavailable_at()]).min(),
            None => {}
        }
    }
    overdue
}

impl Watched {
    /// Tells what was found of `folder`, if it's still watched and that isn't what was last told.
    fn say(&mut self, folder: &AbsolutePath, unavailable: Option<Unavailable>) {
        let Some(told) = self.folders.get_mut(folder) else { return };
        if told.as_ref() != Some(&unavailable) && (self.tell)(News { folder: folder.clone(), unavailable: unavailable.clone() }) {
            *told = Some(unavailable);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    use tokio::sync::mpsc;

    use super::super::drives::{Patience, silence};
    use super::*;

    const OFTEN: Duration = Duration::from_millis(10);
    const HOUR: Duration = Duration::from_secs(3600);

    /// A watch, what it told that was taken, and how many of its next news are refused.
    fn watching(every: Duration) -> (DriveWatch, mpsc::UnboundedReceiver<News>, Arc<AtomicUsize>) {
        let (tells, told) = mpsc::unbounded_channel();
        let refused = Arc::new(AtomicUsize::new(0));
        let left = refused.clone();
        let tell = move |news| left.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err() && tells.send(news).is_ok();
        (DriveWatch::start(every, None, tell), told, refused)
    }

    /// [`watching`], told of mounts and unmounts by hand.
    fn hearing(every: Duration) -> (DriveWatch, mpsc::UnboundedReceiver<News>, watch::Sender<()>) {
        let (tells, told) = mpsc::unbounded_channel();
        let mounts = watch::Sender::new(());
        (DriveWatch::start(every, Some(mounts.subscribe()), move |news| tells.send(news).is_ok()), told, mounts)
    }

    async fn next(told: &mut mpsc::UnboundedReceiver<News>) -> News {
        tokio::time::timeout(Duration::from_secs(20), told.recv()).await.expect("nothing was told").unwrap()
    }

    fn folder(at: &Path) -> AbsolutePath {
        AbsolutePath::new(at).unwrap()
    }

    fn there(folder: &AbsolutePath) -> News {
        News { folder: folder.clone(), unavailable: None }
    }

    fn missing(folder: &AbsolutePath) -> News {
        News { folder: folder.clone(), unavailable: Some(Unavailable::FolderMissing { path: folder.clone() }) }
    }

    fn only(folder: &AbsolutePath) -> BTreeSet<AbsolutePath> {
        BTreeSet::from([folder.clone()])
    }

    /// Each change is told once, however many polls go by, and what wasn't taken again till it is.
    #[tokio::test]
    async fn each_change_is_told_once_and_again_only_till_its_taken() {
        let dir = tempfile::tempdir().unwrap();
        let (films, other) = (folder(&dir.path().join("films")), folder(&dir.path().join("other")));
        std::fs::create_dir(&films).unwrap();
        let (watch, mut told, refused) = watching(OFTEN);
        watch.want(only(&films));
        assert_eq!(next(&mut told).await, there(&films));
        for full in [0, 3] {
            refused.store(full, SeqCst);
            std::fs::remove_dir(&films).unwrap();
            assert_eq!(next(&mut told).await, missing(&films));
            assert_eq!(refused.load(SeqCst), 0, "told as often as it was refused, and once more");
            std::fs::create_dir(&films).unwrap();
            assert_eq!(next(&mut told).await, there(&films));
        }
        // Each news of another folder comes with a poll of this one: nothing new is told of it.
        watch.want(BTreeSet::from([films.clone(), other.clone()]));
        assert_eq!(next(&mut told).await, missing(&other));
        for _ in 0..3 {
            std::fs::create_dir(&other).unwrap();
            assert_eq!(next(&mut told).await, there(&other));
            std::fs::remove_dir(&other).unwrap();
            assert_eq!(next(&mut told).await, missing(&other));
        }
    }

    /// Whoever listens forgot a folder it no longer wanted: wanted again, however fast, it's told of anew, at once.
    #[tokio::test]
    async fn a_folder_wanted_again_is_told_of_anew() {
        let dir = tempfile::tempdir().unwrap();
        let films = folder(dir.path());
        let (watch, mut told, _) = watching(HOUR);
        watch.want(only(&films));
        assert_eq!(next(&mut told).await, there(&films));
        watch.want(BTreeSet::new());
        watch.want(only(&films));
        assert_eq!(next(&mut told).await, there(&films));
    }

    /// A drive that doesn't answer is told of once it's been silent for long enough, not before, and as it answers.
    #[tokio::test]
    async fn a_silent_drive_is_told_of_after_its_patience_and_as_it_answers() {
        let dir = tempfile::tempdir().unwrap();
        let films = folder(dir.path());
        let patience = Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_millis(800) };
        let drive = silence(dir.path(), patience);
        let (watch, mut told, _) = watching(OFTEN);
        let asked = std::time::Instant::now();
        watch.want(only(&films));
        let cant_open = News { folder: films.clone(), unavailable: Some(Unavailable::CantOpen { path: films.clone() }) };
        assert_eq!(next(&mut told).await, cant_open);
        assert!(asked.elapsed() >= patience.unavailable_after, "told after {:?}", asked.elapsed());
        assert_eq!(drive.outside(), 0, "asked on the drive's own thread");
        drive.answers(true);
        assert_eq!(next(&mut told).await, there(&films));
    }

    /// An unmount and a mount are told of at once, the next poll hours away. Events that say nothing new, doubled or false, tell
    /// nothing; one that comes before what it's of tells nothing either, and the next does.
    #[tokio::test]
    async fn a_mount_or_unmount_is_told_of_at_once_and_an_event_of_nothing_isnt() {
        let dir = tempfile::tempdir().unwrap();
        let (films, other) = (folder(&dir.path().join("films")), folder(&dir.path().join("other")));
        std::fs::create_dir(&films).unwrap();
        let (watch, mut told, mounts) = hearing(HOUR);
        watch.want(only(&films));
        assert_eq!(next(&mut told).await, there(&films));
        for _ in 0..3 {
            // Early: it's still there.
            mounts.send_replace(());
            std::fs::remove_dir(&films).unwrap();
            (0..3).for_each(|_| mounts.send_replace(()));
            assert_eq!(next(&mut told).await, missing(&films));
            std::fs::create_dir(&films).unwrap();
            mounts.send_replace(());
            assert_eq!(next(&mut told).await, there(&films));
        }
        // Told of last, so by then every event before it had its question.
        watch.want(BTreeSet::from([films.clone(), other.clone()]));
        assert_eq!(next(&mut told).await, missing(&other));
        assert!(told.try_recv().is_err());
    }

    /// What no event tells of is found by the poll, and by the faster one once nothing tells of events any more.
    #[tokio::test]
    async fn a_lost_event_is_made_up_for_by_the_poll() {
        let dir = tempfile::tempdir().unwrap();
        let films = folder(&dir.path().join("films"));
        for ends in [false, true] {
            std::fs::create_dir(&films).unwrap();
            // Slowed down for events, this one would poll in hours.
            let (watch, mut told, mounts) = hearing(if ends { Duration::from_secs(300) / COVERED } else { OFTEN });
            watch.want(only(&films));
            assert_eq!(next(&mut told).await, there(&films));
            std::fs::remove_dir(&films).unwrap();
            if ends {
                drop(mounts);
            }
            assert_eq!(next(&mut told).await, missing(&films));
        }
    }

    /// Events, however many, neither put off the poll nor ask more than ten times a second.
    #[tokio::test(start_paused = true)]
    async fn many_events_ask_at_most_so_often_and_dont_put_off_the_poll() {
        let mounts = watch::Sender::new(());
        let mut heard = Some(mounts.subscribe());
        let began = tokio::time::Instant::now();
        let (mut hears, mut asked) = (began, 0);
        while began.elapsed() < Duration::from_secs(10) {
            (0..100).for_each(|_| mounts.send_replace(()));
            assert!(moved(&mut heard, hears).await);
            hears = tokio::time::Instant::now() + APART;
            asked += 1;
        }
        assert!((90..=101).contains(&asked), "asked {asked} times in 10 s");
    }

    /// A silent drive is told of as its patience ends, though the next poll is hours away and events come all the while: they
    /// neither shorten the wait nor begin it anew, and ask it nothing more.
    #[tokio::test]
    async fn events_neither_hasten_nor_put_off_a_silent_drive() {
        let dir = tempfile::tempdir().unwrap();
        let films = folder(dir.path());
        let patience = Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_millis(1500) };
        let drive = silence(dir.path(), patience);
        let (watch, mut told, mounts) = hearing(HOUR);
        let asked = std::time::Instant::now();
        watch.want(only(&films));
        let events = tokio::spawn(async move {
            // None in the last second: what tells of it then is its own time.
            while asked.elapsed() < patience.unavailable_after - Duration::from_millis(1000) {
                mounts.send_replace(());
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            mounts
        });
        let cant_open = News { folder: films.clone(), unavailable: Some(Unavailable::CantOpen { path: films.clone() }) };
        assert_eq!(next(&mut told).await, cant_open);
        assert!(asked.elapsed() >= patience.unavailable_after, "told after {:?}", asked.elapsed());
        assert_eq!(drive.held(), 1, "one question waits, however many events came");
        drive.answers(true);
        assert_eq!(next(&mut told).await, there(&films));
        drop(events.await);
    }

    /// Nothing is told once it's dropped, by a question still unanswered then either.
    #[tokio::test]
    async fn nothing_is_told_once_its_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let films = folder(dir.path());
        let drive = silence(dir.path(), Patience { wait: Duration::from_secs(20), unavailable_after: HOUR });
        let (watch, mut told, _) = watching(OFTEN);
        watch.want(only(&films));
        while !drive.waiting() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(watch);
        drive.answers(true);
        // Asked after it on the same thread.
        drives::ask(dir.path(), || ()).unwrap();
        assert!(told.recv().await.is_none(), "told of a folder nobody watches");
    }

    /// With nothing to watch it sleeps: the runtime doesn't wake for it while a minute goes by.
    #[tokio::test(flavor = "current_thread", start_paused = true)]
    async fn with_nothing_to_watch_it_sleeps() {
        let (_watch, _told, mounts) = hearing(Duration::from_millis(500));
        tokio::task::yield_now().await;
        mounts.send_replace(());
        let metrics = tokio::runtime::Handle::current().metrics();
        let parked = metrics.worker_park_count(0);
        tokio::time::sleep(Duration::from_secs(60)).await;
        // The timer wheel wakes a few times on the way to a minute; a ticking watch, over a hundred.
        assert!(metrics.worker_park_count(0) - parked <= 10);
    }
}
