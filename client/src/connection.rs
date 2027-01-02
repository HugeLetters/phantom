//! The connection to the service (#113): reaching it, replacing one from another build or one
//! that's stopping, starting it, and losing it. One owner runs it (the CLI's connect, the app's
//! connection thread); nothing else connects, starts or replaces a service. [`World`] is what the
//! connection carries out a [`Do`] with: the socket, or a fake on a virtual clock.
//!
//! ```text
//! Connecting --hello, our build--> Connected --closed, after STABLE_AFTER--> Connecting
//! Connecting, Connected --stopping--> Replacing (looks until it's gone; not asked)
//! Connecting --hello, another build--> Replacing (asks it to stop, looks until it's gone; asked)
//! Connecting, Replacing, Terminating --gone--> Spawning (starts it, looks until it answers) --hello, ours--> Connected
//! Connecting, Replacing, Terminating, Spawning --hello, the build installed since--> Outdated (for good: restart)
//! Spawning --hello, another build--> Lost (someone else's service took the data dir)
//! Connected --closed or stopping, within STABLE_AFTER--> Lost (it crashed: no tight restart loop)
//! Replacing, asked --its stop's progress rises--> Replacing (the deadline counted from then)
//! Replacing, asked --deadline--> Terminating (tells it to quit: SIGTERM) --gone--> Spawning
//! Terminating --deadline, or it can't be told--> Stuck (until the person restarts it)
//! Replacing, not asked, Spawning --deadline--> Lost --retry_at--> Connecting
//! Connecting, Replacing (not asked) --silent--> Silent (looks until it answers or goes, as Connecting then)
//! Silent, Stuck --the person restarts the service--> Ending (ends its process by force) --gone--> Spawning
//! Ending --deadline, or it can't be ended--> where it came from, `cant_end` (looks until it answers or goes)
//! ```
//!
//! A service of another build that won't go ends in Stuck, never in Lost: Lost tries again by
//! itself, and each try would meet the same service, ask it again and wait again, for as long as
//! the app runs. One only seen stopping (ours too, finishing a Delete that takes minutes) is never
//! told to quit: past the deadline the connection is Lost, and looks again by itself.
//!
//! One that takes the connection but says nothing (#1915: suspended, or waiting for a broken drive) isn't
//! stopping: it's Silent, and may only be slow, so nothing is done to it until the person says so.
//!
//! One asked to stop that says how far its stop has got (a hello's [`Observed::Going`]) has
//! [`REPLACE_WITHIN`] from the last rise the connection saw (#625): a long stop that goes on is never cut
//! short, and one that sticks exits by itself before then (`proto::STOP_WITHIN`).
//!
//! Tested against fake worlds drawn at random (`tests.rs`) and against every small world, explored
//! with Stateright (`explore.rs`, #617; [docs/research/formal-checks.md](../../docs/research/formal-checks.md)).

use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How often a connection looks again while it waits for a service to go or to answer.
pub(crate) const TICK: Duration = Duration::from_millis(100);
/// How long a service has to go once it's asked to, or seen stopping: shared with the service,
/// whose own stop deadline is shorter (`proto::STOP_WITHIN`). For one asked, counted from the last
/// rise seen in its stop's progress.
pub use proto::REPLACE_WITHIN;
/// How long a service told to quit (SIGTERM) has to go, once it didn't when asked.
pub(crate) const TERMINATE_WITHIN: Duration = Duration::from_secs(10);
/// How often a silent service is looked at: it may stay so for hours.
pub(crate) const SILENT_LOOK: Duration = Duration::from_secs(1);
/// How long a service started has to answer.
pub(crate) const START_WITHIN: Duration = Duration::from_secs(10);
/// How long a lost connection waits before connecting again.
pub(crate) const RETRY_AFTER: Duration = Duration::from_secs(2);
/// How long a connection lasts before losing it means "restart the service, requests wait"
/// rather than "it crashed: lost, requests fail, retry after [`RETRY_AFTER`]". At least
/// `RETRY_AFTER`, so services are never started closer together than that.
pub(crate) const STABLE_AFTER: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum State {
    /// Saying hello to whatever answers the socket.
    Connecting,
    /// A service that won't do (another build, or stopping) has until `deadline` to go.
    Replacing {
        deadline: Instant,
        step: Step,
        /// Asked to stop, as a service of another build: only then is it told to quit past the
        /// deadline. One seen stopping by itself is only waited for.
        asked: bool,
        /// How far its stop had got at the last look that said so: a rise moves the deadline
        /// of one asked to [`REPLACE_WITHIN`] from then.
        progress: Option<u64>,
    },
    /// The service didn't go within [`REPLACE_WITHIN`]: told to quit, it has until `deadline`.
    Terminating {
        deadline: Instant,
        step: Step,
    },
    /// The service didn't go even when told to quit, or couldn't be told (`refused`, why). Final
    /// until the person restarts it ([`Command`]): requests are refused meanwhile, with
    /// [`Lost::StillRunning`].
    Stuck {
        refused: Option<Cant>,
        /// Ending it by force didn't do either: when it's looked at next. It goes on by itself once it goes, or one
        /// of ours answers.
        cant_end: Option<Instant>,
    },
    /// The service took the connection, but doesn't answer a hello. It's looked at again at `look_at`, and the
    /// connection goes on by itself once it answers or goes; requests are refused meanwhile, with
    /// [`Lost::NotAnswering`].
    Silent {
        look_at: Instant,
        /// Ending it by force didn't do, once the person tried.
        cant_end: bool,
    },
    /// The person restarts the service: its process is ended by force, and has until `deadline` to go.
    Ending {
        deadline: Instant,
        step: Step,
        /// It was asked to stop and told to quit before ([`State::Stuck`]), not only silent.
        asked: bool,
    },
    /// A service started has until `deadline` to answer.
    Spawning {
        deadline: Instant,
        step: Step,
    },
    /// A service of our build answered, at `since`.
    Connected {
        since: Instant,
    },
    Lost {
        why: Lost,
        retry_at: Instant,
    },
    /// A service answered as the build installed since this client hashed its own (Phantom
    /// updated). Final: replacing it would only start the same build again.
    Outdated,
}

/// Where a wait is: acting once (asking the old service to stop, telling it to quit, ending it, starting a new
/// one), then looking at `TICK`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    Act,
    LookAt(Instant),
}

/// Why the connection is lost; [`crate::display::connection::lost`] words it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Lost {
    /// A service seen stopping didn't go within [`REPLACE_WITHIN`].
    OldDidNotStop,
    /// The old service didn't go, asked to stop nor told to quit: [`State::Stuck`].
    StillRunning,
    /// The service doesn't answer: [`State::Silent`].
    NotAnswering,
    /// The service started didn't answer within [`START_WITHIN`].
    DidNotStart,
    /// The service went within [`STABLE_AFTER`] of connecting.
    StoppedEarly,
    /// A service of another build answered the one we started: someone else's took the data dir.
    Taken,
    /// The client is [`State::Outdated`]: what a request is refused with.
    Outdated,
    Failed(Cant),
}

/// What the connection couldn't do, with the facts [`crate::display::connection::cant`] words it from.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Cant {
    /// `path` can't be read: our build of the service, to know its id, or the data dir's lock.
    Read { path: PathBuf, error: OsError },
    /// The service next to the client changed as it was looked at: being installed.
    Changing(PathBuf),
    /// `exe` couldn't be started.
    Spawn { exe: PathBuf, error: OsError },
    /// The data dir, or the `service.log` in it, couldn't be made ready to start the service.
    DataDir(OsError),
    /// The service couldn't be told to quit, or ended.
    Tell(TellRefusal),
}

/// Words the error as the OS does, through [`crate::display::connection::cant`].
impl std::fmt::Display for Cant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::display::connection::cant(self).as_str())
    }
}

impl std::error::Error for Cant {}

/// An error the OS gave: its kind, and its code when it has one, so it reads as the OS says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OsError {
    pub kind: std::io::ErrorKind,
    pub code: Option<i32>,
}

impl From<&std::io::Error> for OsError {
    fn from(error: &std::io::Error) -> Self {
        Self { kind: error.kind(), code: error.raw_os_error() }
    }
}

impl From<std::io::Error> for OsError {
    fn from(error: std::io::Error) -> Self {
        Self::from(&error)
    }
}

/// Why the process on the service's socket can't, or mustn't, be told to quit or ended.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TellRefusal {
    /// Which process is at the other end of the socket can't be asked.
    CantName(OsError),
    /// The socket names no process.
    NoPid { pid: i32 },
    /// It's another user's.
    AnotherUser { pid: i32 },
    /// It can't be held (Linux's pidfd) to be told.
    CantHold { pid: i32, error: OsError },
    /// What it runs can't be seen.
    CantSee { pid: i32, error: OsError },
    /// It runs `exe`, which isn't `phantom-service`.
    NotPhantomService { pid: i32, exe: PathBuf },
    /// The signal didn't reach it.
    CantSignal { pid: i32, error: OsError },
    /// This Unix can't say which process it is (neither Linux nor macOS).
    UnsupportedHere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Command(Command),
    /// What the connection saw, at `at`.
    Observed {
        what: Observed,
        at: Instant,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Any request a client makes: held until connected, refused while lost.
    Request,
    /// The person restarts the service, at `at`: a stuck or silent one is ended by force. Elsewhere it changes nothing.
    Restart { at: Instant },
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Observed {
    /// A service answered hello, as `build`.
    Hello {
        build: Build,
    },
    /// A service holds the data dir but doesn't answer: stopping (refused, closed the hello) or
    /// still starting. One stopping that answers the hello says how far its stop has got.
    Going {
        progress: Option<u64>,
    },
    /// A service took the connection and says nothing.
    Silent,
    /// Nothing holds the data dir: no service.
    Gone,
    /// The connection closed: after a `Shutdown`, or while connected.
    Closed,
    Spawned,
    /// The service was told to quit, or its process ended.
    Signalled,
    Failed(Cant),
    /// Time passed: the clock reached `at`.
    Tick,
}

/// Which build a service that answers hello is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Build {
    /// The `phantom-service` this client hashed when it first looked.
    Ours,
    /// The `phantom-service` next to the client now, which isn't ours: Phantom was updated while
    /// the client ran.
    Updated,
    /// Any other: one installed before, or another copy's.
    Other,
}

/// What the connection carries out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Connect and say hello: answered with Hello, Going, Silent, Gone or Failed.
    Hello,
    /// Ask the service that answered hello to stop: answered with Closed.
    Shutdown,
    /// Tell the service on the socket to quit (SIGTERM), or end its process by `force`, once it's certain it's a
    /// `phantom-service` of this user that isn't ours: it's said hello to first, and one that
    /// answers as ours or as the build installed since is answered with that Hello, untold. So is a silent one to be
    /// ended that has said anything since.
    /// Otherwise answered with Signalled; Going or Gone, as a hello is, when nothing is on the
    /// socket to tell; Failed when what is there can't be told.
    Signal { force: bool },
    /// Start `phantom-service`: answered with Spawned or Failed.
    Spawn,
    /// Wait until then: answered with Tick, the time it is.
    Wait(Instant),
}

/// The world a connection connects through: the socket and the clock, or a fake of both.
pub trait World {
    fn now(&self) -> Instant;
    /// Carries out `act` and says what came of it.
    fn run(&mut self, act: &Do) -> Observed;
    /// The connection is now in `state`: told after every decision, before what it asks is carried out.
    fn observed(&mut self, _state: &State) {}
    /// What the window doesn't say: why a service couldn't be ended or told to quit.
    fn log(&mut self, _line: &str) {}
}

/// What a request does in a state: the one place that says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Route {
    /// Wait for the connection: a service is being reached, replaced or started.
    Hold,
    /// Connected: run it now.
    Run,
    /// Lost, stuck, silent or outdated: fail it, with why.
    Refuse(Lost),
}

/// What a request does in `state`: held until connected, run when connected, refused while lost,
/// stuck, silent or outdated.
pub(crate) fn route(state: &State) -> Route {
    match state {
        State::Connected { .. } => Route::Run,
        State::Connecting | State::Replacing { .. } | State::Terminating { .. } | State::Ending { .. } | State::Spawning { .. } => {
            Route::Hold
        }
        State::Lost { why, .. } => Route::Refuse(why.clone()),
        State::Stuck { .. } => Route::Refuse(Lost::StillRunning),
        State::Silent { .. } => Route::Refuse(Lost::NotAnswering),
        State::Outdated => Route::Refuse(Lost::Outdated),
    }
}

/// Only a request is ever refused, while lost, stuck, silent or outdated, with why. Observations never are.
/// A request leaves the state as it is, held or run alike: [`route`] says which. Restarting the service
/// acts only on a stuck or silent connection: anywhere else it's already on its way.
pub fn decide(state: &State, event: &Event) -> Result<State, Lost> {
    match event {
        Event::Command(Command::Request) => match route(state) {
            Route::Hold | Route::Run => Ok(state.clone()),
            Route::Refuse(why) => Err(why),
        },
        Event::Command(Command::Restart { at }) => {
            let ending = |asked| State::Ending { deadline: *at + TERMINATE_WITHIN, step: Step::Act, asked };
            Ok(match state {
                State::Stuck { .. } => ending(true),
                State::Silent { .. } => ending(false),
                State::Connecting
                | State::Replacing { .. }
                | State::Terminating { .. }
                | State::Ending { .. }
                | State::Spawning { .. }
                | State::Connected { .. }
                | State::Lost { .. }
                | State::Outdated => state.clone(),
            })
        }
        Event::Observed { what, at } => Ok(observe(state, what, *at)),
    }
}

/// What a connection does with a request, once [`Requests`] has routed it.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict<T> {
    Run(T),
    Refuse(T, Lost),
}

/// The requests that came before the connection connected, in the order they came. Every change of
/// state, and every request, goes through here: nothing else decides what becomes of one.
#[derive(Debug)]
pub struct Requests<T> {
    held: Vec<T>,
}

impl<T> Default for Requests<T> {
    fn default() -> Self {
        Self { held: Vec::new() }
    }
}

impl<T> Requests<T> {
    /// A request `request` comes in `state`: run, held or refused, with everything held before it
    /// settled first.
    pub fn ask(&mut self, state: &State, request: T) -> Vec<Verdict<T>> {
        self.held.push(request);
        self.settle(state)
    }

    /// The held requests, after `state` changed: all run in order when it's connected, all refused
    /// when it's lost, stuck, silent or outdated, none yet otherwise.
    pub fn settle(&mut self, state: &State) -> Vec<Verdict<T>> {
        match route(state) {
            Route::Hold => Vec::new(),
            Route::Run => self.held.drain(..).map(Verdict::Run).collect(),
            Route::Refuse(why) => self.held.drain(..).map(|r| Verdict::Refuse(r, why.clone())).collect(),
        }
    }

    /// How many are held.
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.held.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

fn observe(state: &State, what: &Observed, at: Instant) -> State {
    use Observed::*;
    // Not `State::*`: its `Lost` would hide the reason's type, its `Silent` what was seen.
    use State::{Connected, Connecting, Ending, Outdated, Replacing, Spawning, Stuck, Terminating};
    let look = Step::LookAt(at + TICK);
    let lost = |why| State::Lost { why, retry_at: at + RETRY_AFTER };
    let replacing = |step, asked| Replacing { deadline: at + REPLACE_WITHIN, step, asked, progress: None };
    let spawning = Spawning { deadline: at + START_WITHIN, step: Step::Act };
    let silent = |cant_end| State::Silent { look_at: at + SILENT_LOOK, cant_end };
    // Asked before, it's Stuck again, which asks nothing of it by itself; only silent, it's looked at on.
    let cant_end = |asked| if asked { Stuck { refused: None, cant_end: Some(at + SILENT_LOOK) } } else { silent(true) };
    match (state, what) {
        (
            Connecting
            | Replacing { .. }
            | Terminating { .. }
            | State::Silent { .. }
            | Stuck { cant_end: Some(_), .. }
            | Ending { .. }
            | Spawning { .. },
            Hello { build: Build::Ours },
        ) => Connected { since: at },
        // Replacing it would only start the same build again.
        (
            Connecting
            | Replacing { .. }
            | Terminating { .. }
            | State::Silent { .. }
            | Stuck { cant_end: Some(_), .. }
            | Ending { .. }
            | Spawning { .. },
            Hello { build: Build::Updated },
        ) => Outdated,
        (Connecting | State::Silent { .. }, Hello { build: Build::Other }) => replacing(Step::Act, true),
        (Connecting | State::Silent { .. }, Going { .. }) => replacing(look, false),
        (
            Connecting | Replacing { .. } | Terminating { .. } | State::Silent { .. } | Stuck { cant_end: Some(_), .. } | Ending { .. },
            Gone,
        ) => spawning,
        (Connecting, Closed | Spawned | Signalled | Tick) => Connecting,

        // It may only be slow: nothing is done to it, and it's looked at until it answers or goes.
        (Connecting | Replacing { asked: false, .. }, Silent) => silent(false),
        (State::Silent { cant_end, .. }, Silent) => silent(*cant_end),
        (State::Silent { .. }, Closed | Spawned | Signalled | Tick) => state.clone(),

        // Still answering: ask again.
        (Replacing { deadline, .. }, Hello { build: Build::Other }) => {
            Replacing { deadline: *deadline, step: Step::Act, asked: true, progress: None }
        }
        // Asked, and its stop goes on: it has the whole time again (#625).
        (Replacing { asked: true, progress: seen, .. }, Going { progress: Some(now) }) if *seen != Some(*now) => {
            Replacing { deadline: at + REPLACE_WITHIN, step: look, asked: true, progress: Some(*now) }
        }
        (Replacing { deadline, asked, progress, .. }, Going { .. } | Silent | Closed) => {
            Replacing { deadline: *deadline, step: look, asked: *asked, progress: *progress }
        }
        // Asking didn't do: told to quit, once.
        (Replacing { deadline, asked: true, .. }, Tick) if at >= *deadline => {
            Terminating { deadline: at + TERMINATE_WITHIN, step: Step::Act }
        }
        // Only seen stopping, maybe finishing what takes long: never told to quit, looked at again.
        (Replacing { deadline, asked: false, .. }, Tick) if at >= *deadline => lost(Lost::OldDidNotStop),
        (Replacing { .. }, Spawned | Signalled | Tick) => state.clone(),

        // Told once: only looked at from then on.
        (Terminating { deadline, .. }, Hello { build: Build::Other } | Going { .. } | Silent | Closed | Signalled) => {
            Terminating { deadline: *deadline, step: look }
        }
        // Nothing more to try: the person decides when to try again.
        (Terminating { step: Step::Act, .. }, Failed(why)) => Stuck { refused: Some(why.clone()), cant_end: None },
        // A hello that failed, as anywhere else.
        (Terminating { step: Step::LookAt(_), .. }, Failed(e)) => lost(Lost::Failed(e.clone())),
        (Terminating { deadline, .. }, Tick) if at >= *deadline => Stuck { refused: None, cant_end: None },
        (Terminating { .. }, Spawned | Tick) => state.clone(),

        // It went, or woke, just before it was ended: nobody was. Looked at anew.
        (Ending { step: Step::Act, .. }, Hello { build: Build::Other } | Going { .. }) => Connecting,
        // Ended once: only looked at from then on.
        (Ending { deadline, asked, .. }, Hello { build: Build::Other } | Going { .. } | Silent | Closed | Signalled) => {
            Ending { deadline: *deadline, step: look, asked: *asked }
        }
        (Ending { step: Step::Act, asked, .. }, Failed(_)) => cant_end(*asked),
        (Ending { step: Step::LookAt(_), .. }, Failed(e)) => lost(Lost::Failed(e.clone())),
        (Ending { deadline, asked, .. }, Tick) if at >= *deadline => cant_end(*asked),
        (Ending { .. }, Spawned | Tick) => state.clone(),
        // Ending it didn't do, so nobody is asked anything more: it's looked at until it goes, or one of ours answers.
        (Stuck { refused, cant_end: Some(_) }, Hello { build: Build::Other } | Going { .. } | Silent | Failed(_)) => {
            Stuck { refused: refused.clone(), cant_end: Some(at + SILENT_LOOK) }
        }
        (Stuck { .. }, Hello { .. } | Going { .. } | Silent | Gone | Closed | Spawned | Signalled | Failed(_) | Tick) => state.clone(),

        // Replacing it would start a second service on the way to one connection.
        (Spawning { .. }, Hello { build: Build::Other }) => lost(Lost::Taken),
        // Not up yet, or not yet holding the data dir: it has until the deadline.
        (Spawning { deadline, .. }, Spawned | Going { .. } | Silent | Gone | Closed | Signalled) => {
            Spawning { deadline: *deadline, step: look }
        }
        (Spawning { deadline, .. }, Tick) if at >= *deadline => lost(Lost::DidNotStart),
        (Spawning { .. }, Tick) => state.clone(),

        // Gone so soon it crashed: lost, so it's started again only after `RETRY_AFTER`.
        (Connected { since }, Closed | Gone | Going { .. }) if at < *since + STABLE_AFTER => lost(Lost::StoppedEarly),
        // No service, as anywhere else: a new one is started, and requests wait for it.
        (Connected { .. }, Closed | Gone) => Connecting,
        (Connected { .. }, Going { .. }) => replacing(look, false),
        (Connected { .. }, Hello { .. } | Silent | Spawned | Signalled | Tick) => state.clone(),

        (Connecting | Replacing { .. } | State::Silent { .. } | Spawning { .. } | Connected { .. }, Failed(e)) => {
            lost(Lost::Failed(e.clone()))
        }

        (State::Lost { retry_at, .. }, Tick) if at >= *retry_at => Connecting,
        (State::Lost { .. }, Hello { .. } | Going { .. } | Silent | Gone | Closed | Spawned | Signalled | Failed(_) | Tick) => {
            state.clone()
        }
        (Outdated, Hello { .. } | Going { .. } | Silent | Gone | Closed | Spawned | Signalled | Failed(_) | Tick) => Outdated,
    }
}

/// The connection as a [`Machine`](machine::Machine): [`decide`] and [`next`], at
/// the clock's `now`.
#[cfg(test)]
pub struct Connection;

#[cfg(test)]
impl machine::Machine for Connection {
    type State = State;
    type Event = Event;
    type Refusal = Lost;
    type World = Instant;
    type Do = Do;

    fn decide(state: &State, event: &Event) -> Result<State, Lost> {
        decide(state, event)
    }

    fn next(state: &State, now: &Instant) -> Option<Do> {
        next(state, *now)
    }
}

/// What to do in `state` at `now`; `None` once connected, where the connection serves its client, or
/// stuck or outdated, where nothing more is done.
pub fn next(state: &State, now: Instant) -> Option<Do> {
    let look = |at: Instant| if now >= at { Do::Hello } else { Do::Wait(at) };
    match state {
        State::Connecting => Some(Do::Hello),
        State::Replacing { step: Step::Act, .. } => Some(Do::Shutdown),
        State::Terminating { step: Step::Act, .. } => Some(Do::Signal { force: false }),
        State::Ending { step: Step::Act, .. } => Some(Do::Signal { force: true }),
        State::Spawning { step: Step::Act, .. } => Some(Do::Spawn),
        State::Replacing { step: Step::LookAt(at), .. }
        | State::Terminating { step: Step::LookAt(at), .. }
        | State::Silent { look_at: at, .. }
        | State::Ending { step: Step::LookAt(at), .. }
        | State::Spawning { step: Step::LookAt(at), .. } => Some(look(*at)),
        State::Stuck { cant_end: Some(at), .. } => Some(look(*at)),
        State::Connected { .. } | State::Stuck { cant_end: None, .. } | State::Outdated => None,
        State::Lost { retry_at, .. } => Some(Do::Wait(*retry_at)),
    }
}

/// One step of a connection: carries out what `state` asks for and decides on what came of it. `None`
/// once connected, stuck or outdated.
pub(crate) fn step(state: &State, world: &mut impl World) -> Option<State> {
    let act = next(state, world.now())?;
    Some(carry_out(state, world, &act))
}

/// `act` carried out in `state`, and what came of it decided.
fn carry_out(state: &State, world: &mut impl World, act: &Do) -> State {
    let what = world.run(act);
    let next = decide(state, &Event::Observed { what: what.clone(), at: world.now() }).expect("observations are never refused");
    if let Some(line) = gave_up(state, &what, &next) {
        world.log(&line);
    }
    world.observed(&next);
    next
}

/// Why the step from `from` to `to` gave up on ending a service, or on telling it to quit: for the log, as the window
/// says only that it couldn't.
fn gave_up(from: &State, what: &Observed, to: &State) -> Option<String> {
    let ending =
        matches!(from, State::Ending { .. }) && matches!(to, State::Stuck { cant_end: Some(_), .. } | State::Silent { cant_end: true, .. });
    match what {
        Observed::Failed(why) if ending => Some(format!("couldn't end the service: {why}")),
        _ if ending => Some("couldn't end the service: it's still running after being ended by force".into()),
        Observed::Failed(why) if matches!((from, to), (State::Terminating { .. }, State::Stuck { .. })) => {
            Some(format!("couldn't tell the old service to quit: {why}"))
        }
        _ => None,
    }
}

/// One turn of a connection that also hears from outside (the app's thread): `event` decided, then
/// what each state asks carried out, until the connection waits ([`Do::Wait`], for the caller to
/// carry out while it listens) or has nothing to do (connected, stuck or outdated). A request
/// changes no state: [`Requests`] says what becomes of it.
pub fn turn(state: &State, world: &mut impl World, event: &Event) -> State {
    let mut state = decide(state, event).unwrap_or_else(|_| state.clone());
    world.observed(&state);
    loop {
        match next(&state, world.now()) {
            Some(Do::Wait(_)) | None => return state,
            Some(act) => state = carry_out(&state, world, &act),
        }
    }
}

/// Turns of a connection from `state` until it's connected, lost, stuck, silent or outdated.
pub fn settle(mut state: State, world: &mut impl World) -> State {
    while !matches!(state, State::Lost { .. } | State::Stuck { .. } | State::Silent { .. }) {
        match step(&state, world) {
            Some(next) => state = next,
            None => break,
        }
    }
    state
}

#[cfg(test)]
mod explore;
#[cfg(test)]
mod tests;
