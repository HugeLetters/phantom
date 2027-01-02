//! Asking a drive without ever waiting on it for long (#835): a network volume or a USB drive can
//! stop answering without going away, and a `stat` or `read_dir` of it then waits in the kernel until
//! it answers again.
//!
//! [`ask`] runs a question (a closure that stats or reads under a destination) on that drive's own
//! thread and waits at most [`Patience::wait`] for it; [`tell`] hands it something to do there, and waits
//! for none of it; [`tell_behind`] does so once nothing else is asked of the drive. Past that the drive is [`Silent`], and every
//! later question to it is answered so at once, without running, until the stuck one returns: the
//! drive holds up its caller once per silence, for at most that long. A question asked inside one runs
//! where it is. [`look`] runs what may take long, beside that thread and a few at a time.
//!
//! [`feel`] asks a drive over and over, waited for by nobody, whether a folder there can be reached; [`silent`] says
//! whether it's known not to answer, and asks nothing.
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

use proto::{AbsolutePath, TorrentId, Unavailable};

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
        Instant::now() >= self.unavailable_at()
    }

    /// When it will have been.
    pub fn unavailable_at(&self) -> Instant {
        self.since + self.patience.unavailable_after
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
    /// What's run once nothing else is asked of it ([`tell_behind`]).
    behind: Behind,
    stuck: Option<Stuck>,
    /// The folders [`feel`] asked it of that it hasn't answered yet, since when.
    felt: HashMap<AbsolutePath, Instant>,
}

impl Drive {
    /// Since its oldest question.
    fn silent(&self, patience: Patience) -> Option<Silent> {
        let felt = self.felt.values().copied().filter(|since| since.elapsed() >= patience.wait);
        let since = self.stuck.map(|stuck| stuck.since).into_iter().chain(felt).min()?;
        Some(Silent { since, patience })
    }
}

type Behind = Arc<Mutex<VecDeque<Job>>>;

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

/// [`tell`], but behind everything else asked of the drive by the time it's run, and in turn with the others told so: a
/// slice of what takes long. However many wait, a question waits for no more than the one that runs.
pub fn tell_behind(destination: &Path, f: impl FnOnce() + Send + 'static) {
    let drive = drive_of(destination);
    let mut drives = DRIVES.lock().unwrap();
    // Wakes the thread, which finds it there: only once it's pushed, which this holds the lock for.
    send(&mut drives, &drive, Box::new(|| drop(DRIVES.lock().unwrap())));
    drives[&drive].behind.lock().unwrap().push_back(Box::new(f));
}

/// How many slices wait behind what else is asked of the drive `destination` is on ([`tell_behind`]).
#[cfg(test)]
pub fn behind(destination: &Path) -> usize {
    DRIVES.lock().unwrap().get(&drive_of(destination)).map_or(0, |drive| drive.behind.lock().unwrap().len())
}

/// Waits for what runs on each drive's thread now and what's told it, but for what's behind that, as the service stops: for
/// [`Patience::wait`] at most, all of them at once.
pub fn finish() {
    let (over, done) = mpsc::channel();
    let mut drives = DRIVES.lock().unwrap();
    let answer: Vec<PathBuf> = drives.iter().filter(|(at, d)| d.silent(patience(at)).is_none()).map(|(at, _)| at.clone()).collect();
    for drive in &answer {
        let over = over.clone();
        send(
            &mut drives,
            drive,
            Box::new(move || {
                let _ = over.send(());
            }),
        );
    }
    drop(drives);
    let until = Instant::now() + answer.iter().map(|drive| patience(drive).wait).min().unwrap_or_default();
    for _ in answer {
        if done.recv_timeout(until.saturating_duration_since(Instant::now())).is_err() {
            return;
        }
    }
}

/// Asks the drive `folder` is on whether that can be reached ([`super::files::reachable`]), waited for by nobody: `found`
/// is told on the drive's thread. Asks nothing while the last question of `folder` is unanswered; one that stays so for
/// [`Patience::wait`] makes the drive [`silent`].
pub fn feel(folder: &AbsolutePath, found: impl FnOnce(Option<Unavailable>) + Send + 'static) {
    let drive = drive_of(folder);
    let mut drives = DRIVES.lock().unwrap();
    if drives.get(&drive).is_some_and(|d| d.felt.contains_key(folder)) {
        return;
    }
    let (at, of) = (drive.clone(), folder.clone());
    let feels = move || {
        let unavailable = super::files::reachable(&of);
        if let Some(d) = DRIVES.lock().unwrap().get_mut(&at) {
            d.felt.remove(&of);
            // It answers: the folders it wasn't asked of yet waited for their turn, not for it.
            d.felt.values_mut().for_each(|since| *since = Instant::now());
        }
        found(unavailable);
    };
    send(&mut drives, &drive, Box::new(feels));
    drives.get_mut(&drive).expect("just sent to").felt.insert(folder.clone(), Instant::now());
}

/// Whether the drive `destination` is on is known not to answer: it's stuck on a question, or on one of [`feel`]'s for
/// [`Patience::wait`]. Asks nothing.
pub fn silent(destination: &Path) -> Option<Silent> {
    let drive = drive_of(destination);
    let patience = patience(&drive);
    DRIVES.lock().unwrap().get(&drive)?.silent(patience)
}

/// [`tell`], but `next` is run again and again while it says there's more, each time behind what else was asked of the
/// drive meanwhile: many small things hold up no question.
pub fn tell_each(destination: &Path, next: impl FnMut() -> bool + Send + 'static) {
    fn again(drive: PathBuf, mut next: impl FnMut() -> bool + Send + 'static) {
        if next() {
            let at = drive.clone();
            send(&mut DRIVES.lock().unwrap(), &drive, Box::new(move || again(at, next)));
        }
    }
    let drive = drive_of(destination);
    let at = drive.clone();
    send(&mut DRIVES.lock().unwrap(), &drive, Box::new(move || again(at, next)));
}

/// Sends `job` to `drive`'s thread, started again if it ended.
fn send(drives: &mut HashMap<PathBuf, Drive>, drive: &Path, job: Job) {
    let job = match drives.get(drive) {
        Some(d) => d.jobs.send(job).err().map(|e| e.0),
        None => Some(job),
    };
    if let Some(job) = job {
        // One whose thread died of a panic leaves what's still behind it.
        let behind = drives.remove(drive).map(|d| d.behind).unwrap_or_default();
        let jobs = start(drive.to_owned(), behind.clone());
        jobs.send(job).expect("its thread is waiting");
        drives.insert(drive.to_owned(), Drive { jobs, behind, stuck: None, felt: HashMap::new() });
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
        let silent = drives.get(&drive).and_then(|d| d.silent(patience));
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
    // A test's drive that isn't silenced does answer, however long a loaded machine takes: its start goes by what it says.
    #[cfg(test)]
    let waits = if glance && silenced(&drive).is_none() { Duration::from_secs(60) } else { waits };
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

/// How many looks at torrents' files go on at a time on a drive, in each lane ([`look`]): those that hang aren't counted.
pub const LOOKS: usize = 4;

/// How many threads a lane has at most, the hung ones too: each ends only as its drive answers.
const LOOK_THREADS: usize = 4 * LOOKS;

/// The looks of one drive and lane, by both. Gone once none goes on.
static LOOKING: LazyLock<Mutex<HashMap<Lane, Looks>>> = LazyLock::new(Mutex::default);

type Lane = (PathBuf, bool);

#[derive(Default)]
struct Looks {
    waiting: VecDeque<(Arc<Beat>, Job)>,
    going: Vec<Arc<Beat>>,
}

/// A look asked for, as its drive answers it.
#[derive(Default)]
struct Beat {
    /// When it last had an answer; none till its turn.
    at: Mutex<Option<Instant>>,
    /// The torrent it's of, if it's one of a torrent's.
    of: Option<TorrentId>,
}

impl Beat {
    fn beats(&self) {
        *self.at.lock().unwrap() = Some(Instant::now());
    }

    /// Whether it began, and its drive hasn't answered it for so long that it's unavailable.
    fn hangs(&self, patience: Patience) -> bool {
        self.at.lock().unwrap().is_some_and(|at| at.elapsed() >= patience.unavailable_after)
    }
}

/// A look asked for ([`look`]).
pub struct Turn {
    lane: Lane,
    beat: Arc<Beat>,
}

impl Turn {
    /// Whether its drive hasn't answered it for [`Patience::unavailable_after`], or has no thread left to begin it on.
    pub fn hangs(&self) -> bool {
        let patience = patience(&self.lane.0);
        let mut looking = LOOKING.lock().unwrap();
        let full = looking.get_mut(&self.lane).is_some_and(|looks| {
            let _ = looks.fill(&self.lane, patience);
            looks.full(patience)
        });
        let begun = self.beat.at.lock().unwrap().is_some();
        if begun { self.beat.hangs(patience) } else { full }
    }
}

impl Looks {
    /// Every thread it may have hangs.
    fn full(&self, patience: Patience) -> bool {
        self.going.len() >= LOOK_THREADS && self.going.iter().all(|beat| beat.hangs(patience))
    }

    /// Whether one more may go on: those that hang take only a thread.
    fn room(&self, patience: Patience) -> bool {
        self.going.len() < LOOK_THREADS && self.going.iter().filter(|beat| !beat.hangs(patience)).count() < LOOKS
    }

    /// Begins those that wait, as many as may go on.
    fn fill(&mut self, lane: &Lane, patience: Patience) -> std::io::Result<()> {
        while self.room(patience) {
            let Some((beat, first)) = self.waiting.pop_front() else { break };
            beat.beats();
            let (at, first) = (lane.clone(), Arc::new(Mutex::new(Some((beat.clone(), first)))));
            let runs = first.clone();
            let thread = std::thread::Builder::new().name("look".into());
            if let Err(e) = thread.spawn(move || look_in_turn(&at, runs.lock().unwrap().take().expect("its first"))) {
                *beat.at.lock().unwrap() = None;
                self.waiting.push_front(first.lock().unwrap().take().expect("never begun"));
                return Err(e);
            }
            self.going.push(beat);
        }
        Ok(())
    }
}

/// Has `f`, a look that takes as long as it takes, run on a thread beside the drive's own, in turn: at most
/// [`LOOKS`] go on at a time on the drive `destination` is on, and as many of those a command waits for (`awaited`),
/// which so wait behind no others. `f` says with what it's given that the drive answers. One it doesn't answer for
/// [`Patience::unavailable_after`] hangs, and gives its turn to the next: another drive may be there by now. What `f` asks is
/// asked where it runs. The drive's own thread goes on answering, so it's silent only if a question of its own isn't
/// answered. None once as many hang as may, or while one `of` the same torrent hangs: a torrent takes no more than its own
/// thread from the others there, and is looked at again once that one is over. `f` mustn't panic.
pub fn look(
    destination: &Path,
    awaited: bool,
    of: Option<TorrentId>,
    f: impl FnOnce(&dyn Fn()) + Send + 'static,
) -> std::io::Result<Option<Turn>> {
    let lane = (drive_of(destination), awaited);
    let patience = patience(&lane.0);
    let mut looking = LOOKING.lock().unwrap();
    let hangs = |looks: &Looks| looks.going.iter().any(|beat| beat.of == of && beat.hangs(patience));
    if of.is_some() && [true, false].iter().filter_map(|awaited| looking.get(&(lane.0.clone(), *awaited))).any(hangs) {
        return Ok(None);
    }
    let looks = looking.entry(lane.clone()).or_default();
    if looks.full(patience) {
        return Ok(None);
    }
    let beat = Arc::new(Beat { of, ..Beat::default() });
    let beats = beat.clone();
    looks.waiting.push_back((beat.clone(), Box::new(move || f(&|| beats.beats()))));
    if let Err(e) = looks.fill(&lane, patience)
        && looks.going.is_empty()
    {
        looking.remove(&lane);
        return Err(e);
    }
    Ok(Some(Turn { lane, beat }))
}

/// A look's thread: runs `first`, then those that wait in `lane` until none does, or enough others go on since it hung.
fn look_in_turn(lane: &Lane, first: (Arc<Beat>, Job)) {
    INSIDE.set(true);
    let mut next = Some(first);
    while let Some((beat, look)) = next.take() {
        look();
        let mut looking = LOOKING.lock().unwrap();
        let looks = looking.get_mut(lane).expect("there while one goes on");
        looks.going.retain(|going| !Arc::ptr_eq(going, &beat));
        if looks.room(patience(&lane.0)) {
            next = looks.waiting.pop_front();
        }
        if let Some((beat, _)) = &next {
            beat.beats();
            looks.going.push(beat.clone());
        }
        if looks.going.is_empty() {
            looking.remove(lane);
        }
    }
}

/// A drive's thread: runs its questions one by one, with none left what's `behind` them, and ends once none came for [`IDLE`].
fn start(drive: PathBuf, behind: Behind) -> mpsc::Sender<Job> {
    let (jobs, next) = mpsc::channel::<Job>();
    std::thread::Builder::new()
        .name("drive".into())
        .spawn(move || {
            INSIDE.set(true);
            loop {
                if let Ok(job) = next.try_recv() {
                    job();
                    continue;
                }
                let slice = behind.lock().unwrap().pop_front();
                if let Some(slice) = slice {
                    slice();
                    continue;
                }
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
    patience: Mutex<Patience>,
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

    /// Its questions are waited for, and its destination unavailable, as `patience` says from now: a short one only while the
    /// test holds the drive, as a loaded machine is slower than that to answer one that isn't.
    pub fn waited_for(&self, patience: Patience) {
        *self.silenced.patience.lock().unwrap() = patience;
    }

    /// Has the folder itself answer, as a server's remembered one does: only what's in it waits.
    pub fn folder_answers(&self) {
        self.silenced.folder_answers.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Another drive is mounted there, which answers; what hung on this one still does.
    pub fn swapped(&self) {
        SILENCED.lock().unwrap().retain(|(at, _)| !self.at.contains(at));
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
        patience: Mutex::new(patience),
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
    silenced(drive).map_or(PATIENCE, |s| *s.patience.lock().unwrap())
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
    if slow > Duration::from_millis(20) {
        std::thread::sleep(slow);
    } else {
        // Many short sleeps would add up: each takes some 60 ms more on GitHub's macOS runner.
        let began = Instant::now();
        while began.elapsed() < slow {
            std::thread::yield_now();
        }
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

    /// Two folders on one drive, and what holds the mounts pretended for them.
    #[cfg(target_os = "macos")]
    fn two_on_a_drive() -> ([AbsolutePath; 2], PathBuf, ()) {
        // Never mounted: only the name says it's a drive.
        let drive = PathBuf::from("/Volumes/phantom test, not there");
        (["films", "music"].map(|folder| AbsolutePath::new(drive.join(folder)).unwrap()), drive, ())
    }

    #[cfg(target_os = "linux")]
    fn two_on_a_drive() -> ([AbsolutePath; 2], PathBuf, (tempfile::TempDir, crate::platform::Pretend)) {
        let dir = tempfile::tempdir().unwrap();
        let at = dir.path().canonicalize().unwrap();
        let (drive, mounts) = (at.join("nas"), crate::platform::pretend(&at));
        mounts.set(&[], &[&drive]);
        (["films", "music"].map(|folder| AbsolutePath::new(drive.join(folder)).unwrap()), drive, (dir, mounts))
    }

    /// Of two folders on one drive each has a question of its own under way, one at most. The drive is silent for both
    /// while either waits too long, and as it answers one the other's wait begins anew.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn a_drive_that_doesnt_answer_of_one_folder_is_silent_for_the_other_and_answers_each_once() {
        let ([films, music], drive, _mounts) = two_on_a_drive();
        let wait = Duration::from_secs(1);
        let patience = silence(&drive, Patience { wait, unavailable_after: 2 * wait });
        patience.answers(true);
        let gate = Arc::new(super::super::files::Gate::default());
        gate.hold(true);
        let waits = gate.clone();
        tell(&films, move || waits.wait());
        let (says, said) = mpsc::channel();
        let asked = Instant::now();
        let other = music.clone();
        let first = says.clone();
        feel(&films, move |found| {
            // Answered of this one, not of the other yet.
            first.send(("films", found, silent(&other).is_some())).unwrap();
        });
        let second = says.clone();
        feel(&music, move |found| second.send(("music", found, false)).unwrap());
        for folder in [&films, &music] {
            feel(folder, |_| panic!("asked again, its last question unanswered"));
        }
        assert!(silent(&films).is_none(), "not silent before it was waited for");
        let until = |what: &str, holds: &dyn Fn() -> bool| {
            while !holds() {
                assert!(asked.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until("never silent", &|| silent(&films).is_some());
        assert!(asked.elapsed() >= wait, "silent too soon");
        assert_eq!(silent(&films).unwrap().since, silent(&music).unwrap().since, "one drive, since its oldest question");
        assert!(ask(&music, || ()).is_err(), "nothing waits for it");
        until("never silent long enough", &|| silent(&music).is_some_and(|silent| silent.unavailable()));
        gate.hold(false);
        let next = || said.recv_timeout(Duration::from_secs(20)).unwrap();
        let away = Some(Unavailable::DriveNotConnected { name: drive.file_name().unwrap().to_string_lossy().into_owned() });
        assert_eq!(next(), ("films", away.clone(), false));
        assert_eq!(next(), ("music", away, false));
        assert!(silent(&films).is_none() && silent(&music).is_none());
        let again = says.clone();
        feel(&films, move |found| again.send(("films again", found, false)).unwrap());
        assert_eq!(next().0, "films again");
    }

    /// What's told behind the rest is run once nothing else is asked of the drive, one between two questions at most.
    #[test]
    fn whats_told_behind_waits_for_every_question_and_holds_up_each_by_one_at_most() {
        let dir = tempfile::tempdir().unwrap();
        let order: Arc<Mutex<Vec<&'static str>>> = Arc::default();
        let says = |what: &'static str| {
            let order = order.clone();
            move || order.lock().unwrap().push(what)
        };
        let gate = Arc::new(super::super::files::Gate::default());
        gate.hold(true);
        let waits = gate.clone();
        tell(dir.path(), move || waits.wait());
        let (one, at, again) = (says("behind"), dir.path().to_owned(), says("asked by it"));
        tell_behind(dir.path(), move || {
            one();
            send(&mut DRIVES.lock().unwrap(), &drive_of(&at), Box::new(again));
        });
        tell_behind(dir.path(), says("behind too"));
        tell(dir.path(), says("asked"));
        let (last, over) = mpsc::channel();
        tell_behind(dir.path(), move || last.send(()).unwrap());
        gate.hold(false);
        over.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(*order.lock().unwrap(), ["asked", "behind", "asked by it", "behind too"]);
    }

    /// Looks that hang take no turns: those behind them that answer all get one, asked for by nobody meanwhile.
    #[test]
    fn looks_that_answer_all_go_on_behind_as_many_that_hang() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let dir = tempfile::tempdir().unwrap();
        let _drive = silence(dir.path(), Patience { wait: Duration::from_millis(50), unavailable_after: Duration::from_millis(200) });
        let until = |what: &str, holds: &dyn Fn() -> bool| {
            let began = Instant::now();
            while !holds() {
                assert!(began.elapsed() < Duration::from_secs(10), "{what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let (hung, gate) = (Arc::new(super::super::files::Gate::default()), Arc::new(super::super::files::Gate::default()));
        hung.hold(true);
        gate.hold(true);
        let waits_at = |gate: &Arc<super::super::files::Gate>, done: &Arc<AtomicUsize>| {
            let (gate, done) = (gate.clone(), done.clone());
            let turn = look(dir.path(), false, None, move |answers| {
                gate.wait();
                answers();
                done.fetch_add(1, SeqCst);
            });
            turn.unwrap().expect("a turn")
        };
        let none = Arc::default();
        let hanging: Vec<_> = (0..LOOKS).map(|_| waits_at(&hung, &none)).collect();
        until("they hang", &|| hung.held() == LOOKS && hanging.iter().all(|turn| turn.hangs()));
        let done = Arc::new(AtomicUsize::new(0));
        let _answering: Vec<_> = (0..2 * LOOKS).map(|_| waits_at(&gate, &done)).collect();
        until("as many as may go on", &|| gate.held() == LOOKS);
        gate.hold(false);
        until("every one had its turn", &|| done.load(SeqCst) == 2 * LOOKS);
        hung.hold(false);
    }
}
