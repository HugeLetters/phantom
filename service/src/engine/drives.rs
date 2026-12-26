//! Asking a drive without ever waiting on it for long (#835): a network volume or a USB drive can
//! stop answering without going away, and a `stat` or `read_dir` of it then waits in the kernel until
//! it answers again.
//!
//! [`ask`] runs a question (a closure that stats or reads under a destination) on that drive's own
//! thread and waits at most [`Patience::wait`] for it; [`tell`] hands it something to do there, and waits
//! for none of it. Past that the drive is [`Silent`], and every
//! later question to it is answered so at once, without running, until the stuck one returns: the
//! drive holds up its caller once per silence, for at most that long. A question asked inside one runs
//! where it is. [`look`] runs what may take long, beside that thread and a few at a time.
//!
//! A drive is what's mounted where a destination is ([`crate::platform::drive_at`]), or on the disk the
//! system is on the destination itself. What a silent drive means is the
//! caller's: [`super::files::unavailable`] counts it unavailable, so nothing is written to it or
//! started on it; a size check holds what it last found until it has been silent for
//! [`Patience::unavailable_after`], and then finds the destination unavailable (rule 3).

use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::platform::Names;

/// How long a question is waited for, and how long a drive is silent before its torrents' destination is
/// unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patience {
    pub wait: Duration,
    pub unavailable_after: Duration,
}

pub const PATIENCE: Patience = Patience { wait: Duration::from_secs(2), unavailable_after: Duration::from_secs(10) };

/// A drive that hasn't answered a question since `since`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Silent {
    pub since: Instant,
    patience: Patience,
}

impl Silent {
    /// Whether it has been silent long enough for its destination to be unavailable.
    pub fn unavailable(&self) -> bool {
        self.since.elapsed() >= self.patience.unavailable_after
    }
}

impl Patience {
    /// How long the start waits for a first answer: a fraction of [`Patience::wait`], so a drive that's silent
    /// doesn't hold the service up, and a torrent whose drive has not answered by then shows Waiting for drive.
    pub fn glance(&self) -> Duration {
        self.wait / 8
    }
}

/// A question, on its drive's thread.
type Job = Box<dyn FnOnce() + Send>;

/// Each drive's thread, and the question it's stuck on, if any.
struct Drive {
    jobs: mpsc::Sender<Job>,
    stuck: Option<Stuck>,
}

#[derive(Clone, Copy)]
struct Stuck {
    since: Instant,
    asked: u64,
}

static DRIVES: LazyLock<Mutex<HashMap<PathBuf, Drive>>> = LazyLock::new(Mutex::default);
static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How long a drive's thread waits for another question before it ends.
const IDLE: Duration = Duration::from_secs(30);

thread_local! {
    /// Whether this thread is a drive's, running a question.
    static INSIDE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f`, a question to the drive `destination` is on, on that drive's thread: what it found, or
/// [`Silent`] if the drive is stuck on an earlier one or doesn't answer this one within [`Patience::wait`].
#[track_caller]
pub fn ask<T: Send + 'static>(destination: &Path, f: impl FnOnce() -> T + Send + 'static) -> Result<T, Silent> {
    put(destination, f, false, false)
}

/// [`ask`], waited for only [`Patience::glance`]: a question that takes longer leaves its drive [`Silent`], as
/// one that takes [`Patience::wait`] does, from now.
#[track_caller]
pub fn glance<T: Send + 'static>(destination: &Path, f: impl FnOnce() -> T + Send + 'static) -> Result<T, Silent> {
    put(destination, f, false, true)
}

/// [`ask`], but run though the drive is stuck, as soon as it isn't: no later question is answered before `f`
/// returns.
#[track_caller]
pub fn ask_in_turn<T: Send + 'static>(destination: &Path, f: impl FnOnce() -> T + Send + 'static) -> Result<T, Silent> {
    put(destination, f, true, false)
}

/// Hands `f` to the drive `destination` is on, run in turn as [`ask_in_turn`] runs it, and waits for none
/// of it: what a caller that may not wait for a drive (the actor) has done there, such as closing its files.
/// A drive that doesn't answer meanwhile holds up only the questions after it, each for at most
/// [`Patience::wait`] as always.
pub fn tell(destination: &Path, f: impl FnOnce() + Send + 'static) {
    if INSIDE.get() {
        return f();
    }
    let drive = drive_of(destination);
    let mut drives = DRIVES.lock().unwrap();
    send(&mut drives, &drive, Box::new(f));
}

/// Sends `job` to `drive`'s thread, started again if it ended.
fn send(drives: &mut HashMap<PathBuf, Drive>, drive: &Path, job: Job) {
    let job = match drives.get(drive) {
        Some(d) => d.jobs.send(job).err().map(|e| e.0),
        None => Some(job),
    };
    if let Some(job) = job {
        let jobs = start(drive.to_owned());
        jobs.send(job).expect("its thread is waiting");
        drives.insert(drive.to_owned(), Drive { jobs, stuck: None });
    }
}

#[track_caller]
fn put<T: Send + 'static>(destination: &Path, f: impl FnOnce() -> T + Send + 'static, in_turn: bool, glance: bool) -> Result<T, Silent> {
    if INSIDE.get() {
        return Ok(f());
    }
    let drive = drive_of(destination);
    let patience = patience(&drive);
    let asked = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (found, answer) = mpsc::sync_channel(1);
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let since = Instant::now();
    {
        let mut drives = DRIVES.lock().unwrap();
        let silent = drives.get(&drive).and_then(|d| d.stuck).map(|stuck| Silent { since: stuck.since, patience });
        if let Some(silent) = silent.filter(|_| !in_turn) {
            return Err(silent);
        }
        let (at, ended) = (drive.clone(), done.clone());
        let job: Job = Box::new(move || {
            let it = f();
            let mut drives = DRIVES.lock().unwrap();
            ended.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(d) = drives.get_mut(&at)
                && d.stuck.is_some_and(|s| s.asked == asked)
            {
                d.stuck = None;
            }
            drop(drives);
            let _ = found.send(it);
        });
        send(&mut drives, &drive, job);
        if let Some(silent) = silent {
            return Err(silent);
        }
    }
    let waits = if glance { patience.glance() } else { patience.wait };
    let wait = || answer.recv_timeout(waits);
    // On a worker of tokio's, the worker's other tasks go on elsewhere meanwhile.
    let got = match tokio::runtime::Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(wait),
        _ => wait(),
    };
    match got {
        Ok(it) => Ok(it),
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!("a question to {} panicked", drive.display()),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let mut drives = DRIVES.lock().unwrap();
            if done.load(std::sync::atomic::Ordering::SeqCst) {
                drop(drives);
                return Ok(answer.recv().expect("sent as it ended"));
            }
            #[cfg(test)]
            if let Some(silenced) = silenced(&drive) {
                silenced.waited_out.lock().unwrap().push(std::panic::Location::caller().to_string());
            }
            let d = drives.get_mut(&drive).expect("its thread runs the question");
            let stuck = *d.stuck.get_or_insert(Stuck { since, asked });
            Err(Silent { since: stuck.since, patience })
        }
    }
}

/// Runs `f` on this thread as on a drive's own: what it asks is asked here.
pub fn beside<T>(f: impl FnOnce() -> T) -> T {
    let was = INSIDE.replace(true);
    let found = f();
    INSIDE.set(was);
    found
}

/// How many looks at torrents' files go on at a time on a drive, in each lane ([`look`]).
pub const LOOKS: usize = 4;

/// The looks that wait their turn, by drive and lane, and how many go on. Gone once none does.
static LOOKING: LazyLock<Mutex<HashMap<(PathBuf, bool), Looks>>> = LazyLock::new(Mutex::default);

#[derive(Default)]
struct Looks {
    waiting: VecDeque<Job>,
    going: usize,
}

/// Has `f`, a look that takes as long as it takes, run on a thread beside the drive's own, in turn: at most
/// [`LOOKS`] go on at a time on the drive `destination` is on, and as many of those a command waits for (`awaited`),
/// which so wait behind no others. What `f` asks is asked where it runs. The drive's own thread goes on answering,
/// so it's silent only if a question of its own isn't answered. `f` mustn't panic.
pub fn look(destination: &Path, awaited: bool, f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let lane = (drive_of(destination), awaited);
    let mut looking = LOOKING.lock().unwrap();
    let looks = looking.entry(lane.clone()).or_default();
    if looks.going < LOOKS {
        let at = lane.clone();
        match std::thread::Builder::new().name("look".into()).spawn(move || look_in_turn(&at)) {
            Ok(_) => looks.going += 1,
            // Those that go on take it in turn.
            Err(_) if looks.going > 0 => {}
            Err(e) => {
                looking.remove(&lane);
                return Err(e);
            }
        }
    }
    looks.waiting.push_back(Box::new(f));
    Ok(())
}

/// A look's thread: runs those that wait in `lane` until none does.
fn look_in_turn(lane: &(PathBuf, bool)) {
    INSIDE.set(true);
    loop {
        let mut looking = LOOKING.lock().unwrap();
        let looks = looking.get_mut(lane).expect("there while one goes on");
        let Some(next) = looks.waiting.pop_front() else {
            looks.going -= 1;
            if looks.going == 0 {
                looking.remove(lane);
            }
            return;
        };
        drop(looking);
        next();
    }
}

/// A drive's thread: runs its questions one by one, and ends once none came for [`IDLE`].
fn start(drive: PathBuf) -> mpsc::Sender<Job> {
    let (jobs, next) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("drive".into())
        .spawn(move || {
            INSIDE.set(true);
            loop {
                match next.recv_timeout(IDLE) {
                    Ok(job) => job(),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Under the lock questions are sent by: none comes once it's gone from the list.
                        let mut drives = DRIVES.lock().unwrap();
                        match next.try_recv() {
                            Ok(job) => {
                                drop(drives);
                                job();
                            }
                            Err(_) => {
                                drives.remove(&drive);
                                return;
                            }
                        }
                    }
                }
            }
        })
        .expect("a thread for the drive's questions");
    jobs
}

/// The name librqbit knows `destination`'s drive by: what hangs on one holds up the torrents on it alone (#1135).
pub fn name(destination: &Path) -> String {
    drive_of(destination).to_string_lossy().into_owned()
}

/// How the drive of `folder` takes names, asked of it; as one that tells the least apart while it doesn't answer.
#[track_caller]
pub fn names(folder: &Path) -> Names {
    let at = folder.to_owned();
    ask(folder, move || {
        wait_if_silenced(&at);
        Names::of(&at)
    })
    .unwrap_or_default()
}

/// The drive `destination` is on, as far as can be told without asking it, else the destination itself.
fn drive_of(destination: &Path) -> PathBuf {
    crate::platform::drive_at(destination).unwrap_or_else(|| destination.to_owned())
}

#[cfg(not(test))]
pub fn patience(_: &Path) -> Patience {
    PATIENCE
}

/// A drive that stops answering without going away, for a test: every stat and read of the engine's
/// size checks under a path [`silence`]ed, on a drive's thread, waits, as on a network volume whose
/// server is paused, until it's let answer or dropped.
#[cfg(test)]
static SILENCED: Mutex<Vec<(PathBuf, Arc<Silenced>)>> = Mutex::new(Vec::new());

#[cfg(test)]
struct Silenced {
    gate: super::files::Gate,
    patience: Patience,
    /// Stats and reads made off a drive's thread while it was silenced.
    outside: std::sync::atomic::AtomicUsize,
    /// Questions to it whose caller waited out its [`Patience::wait`].
    /// Where each was asked.
    waited_out: Mutex<Vec<String>>,
    /// Stats and reads made of what's in the folder, while it answers too.
    looks: std::sync::atomic::AtomicUsize,
    /// The folder itself answers all the same ([`Silence::folder_answers`]).
    folder_answers: std::sync::atomic::AtomicBool,
    /// How long each takes, however well it answers ([`Silence::slow`]).
    slow: Mutex<Duration>,
}

/// A drive silenced under a path, for a test: answers again as it's dropped.
#[cfg(test)]
pub struct Silence {
    at: Vec<PathBuf>,
    silenced: Arc<Silenced>,
}

#[cfg(test)]
impl Silence {
    /// Whether something waits on the silenced drive now.
    pub fn waiting(&self) -> bool {
        self.silenced.gate.waiting()
    }

    /// Lets it answer, or wait_if_silenced it again.
    pub fn answers(&self, answers: bool) {
        self.silenced.gate.hold(!answers);
    }

    /// Has the folder itself answer, as a server's remembered one does: only what's in it waits.
    pub fn folder_answers(&self) {
        self.silenced.folder_answers.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// How many wait on it now.
    pub fn held(&self) -> usize {
        self.silenced.gate.held()
    }

    /// Has every stat and read of it take `each`.
    pub fn slow(&self, each: Duration) {
        *self.silenced.slow.lock().unwrap() = each;
    }

    /// How many questions held up their caller for the whole of [`Patience::wait`]: those found silent
    /// at once aren't counted.
    pub fn waited_out(&self) -> usize {
        self.who_waited().len()
    }

    /// Where each of those was asked, for a test's message.
    pub fn who_waited(&self) -> Vec<String> {
        self.silenced.waited_out.lock().unwrap().clone()
    }

    /// How many stats and reads were made of what's in its folder, so none that only asks whether it can be reached.
    pub fn looks(&self) -> usize {
        self.silenced.looks.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// How many stats and reads of it were made off its drive's thread: each would have held up its caller.
    pub fn outside(&self) -> usize {
        self.silenced.outside.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Drop for Silence {
    fn drop(&mut self) {
        SILENCED.lock().unwrap().retain(|(at, _)| !self.at.contains(at));
        self.silenced.gate.hold(false);
    }
}

/// Stalls the drive under `folder` (as named, and as its links resolve) until the result is dropped,
/// its questions waited for and its destination unavailable as `patience` says.
#[cfg(test)]
pub fn silence(folder: &Path, patience: Patience) -> Silence {
    let silenced = Arc::new(Silenced {
        gate: Default::default(),
        patience,
        outside: Default::default(),
        waited_out: Default::default(),
        looks: Default::default(),
        folder_answers: Default::default(),
        slow: Default::default(),
    });
    silenced.gate.hold(true);
    let mut at = vec![folder.to_owned()];
    at.extend(folder.canonicalize().ok().filter(|c| c != folder));
    SILENCED.lock().unwrap().extend(at.iter().map(|a| (a.clone(), silenced.clone())));
    Silence { at, silenced }
}

#[cfg(test)]
fn silenced(path: &Path) -> Option<Arc<Silenced>> {
    SILENCED.lock().unwrap().iter().find(|(at, _)| path.starts_with(at)).map(|(_, s)| s.clone())
}

#[cfg(test)]
pub fn patience(drive: &Path) -> Patience {
    silenced(drive).map_or(PATIENCE, |s| s.patience)
}

/// Waits while the drive under `path` is [`silence`]ed: where a stat or read of it is made. One made
/// off a drive's thread is counted instead ([`Silence::outside`]), and not held: held, it would hold up
/// the engine for good, and the test would only time out.
#[cfg(test)]
pub fn wait_if_silenced(path: &Path) {
    let Some(silenced) = silenced(path) else { return };
    let folder = SILENCED.lock().unwrap().iter().any(|(at, _)| at == path);
    if !folder {
        silenced.looks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
    let slow = *silenced.slow.lock().unwrap();
    if !slow.is_zero() {
        std::thread::sleep(slow);
    }
    if folder && silenced.folder_answers.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    if !INSIDE.get() {
        if silenced.gate.is_held() {
            silenced.outside.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        return;
    }
    silenced.gate.wait();
}

#[cfg(not(test))]
#[inline]
pub fn wait_if_silenced(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_drive_is_its_volume_under_volumes_else_the_destination() {
        assert_eq!(drive_of(Path::new("/Volumes/Films/new/a")), Path::new("/Volumes/Films"));
        assert_eq!(drive_of(Path::new("/Users/me/Downloads")), Path::new("/Users/me/Downloads"));
    }

    #[test]
    fn a_silent_drive_holds_up_one_question_and_answers_the_rest_at_once_until_it_answers() {
        let dir = tempfile::tempdir().unwrap();
        let patience = Patience { wait: Duration::from_millis(100), unavailable_after: Duration::from_secs(60) };
        let silence = silence(dir.path(), patience);
        let path = dir.path().to_owned();
        let first = ask(dir.path(), move || {
            wait_if_silenced(&path);
            1
        });
        let silent = first.expect_err("silenced");
        assert!(!silent.unavailable());
        let again = ask(dir.path(), || 2);
        assert_eq!(again.map_err(|s| s.since), Err(silent.since), "the same silence");
        assert_eq!(silence.waited_out(), 1, "at once: not waited for");
        silence.answers(true);
        let mut answered = None;
        for _ in 0..2000 {
            if let Ok(n) = ask(dir.path(), || 3) {
                answered = Some(n);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(answered, Some(3), "answers once the stuck question returned");
    }
}
