//! The service's lifecycle explored with Stateright (#1307, after the connection's, #617): the
//! service processes on one data dir and the clients that start, replace and stop them, in every
//! order their steps can take. Where `client`'s `connection::explore` puts one connection against
//! one service, this puts two clients and the processes they start together: two starts racing, an
//! old service asked to make way, Phantom updated while an old app runs, a crash at any point.
//!
//! **What runs is the real code where there is some.** Each client is the real
//! `client::connection` machine (`decide`, `next`); each service's lifetime is the real
//! [`lifetime`] machine (`decide`, `next`, `admit`). What carries them out is written here, step by
//! step after the code that does it, and has to follow that code by hand:
//! - the service's start in [`serve_until_stopped`](super::serve_until_stopped): the data dir's lock
//!   (`acquire_lock`: tries for [`LOCK_WITHIN`], else exits), then the socket (removed, bound), then
//!   `main`'s loop, which decides what comes in except while it stops the engine (while it starts
//!   or restarts it too, #1308), a stop watched from its start, or from a Shutdown during the
//!   engine's start or restart, until the engine is back ([`watch_stop`](super::watch_stop): no
//!   progress for [`proto::STOP_WITHIN`], and it removes the socket and exits), the socket removed once the loop
//!   ends, and what still runs given [`RUNS_OUT_WITHIN`](super::RUNS_OUT_WITHIN). The lock is let go
//!   only when the process is gone ([`std::mem::forget`], #1116);
//! - a Shutdown's connection closed only once the service refuses (`serve_requests`), or at the
//!   client's read timeout, `REPLACE_WITHIN`;
//! - the client's `Socket` (`client/src/lib.rs`): a hello on the socket, else whether a live process
//!   holds the lock; which build answered; telling to quit (SIGTERM, read by `main`'s loop as a
//!   Shutdown) only after a hello says it's another build or refuses; a start runs the build
//!   installed now.
//!
//! **Time.** Every step of a process or a client takes no time unless a fault makes it slow, and the
//! clock moves only when nothing is left to do now: to the next deadline anyone has (a connection's,
//! the lock's wait, the idle grace, the stop's watchdog, what runs out). A connection looks again
//! only when it would see something new: the many looks of a wait that see the same are skipped.
//! Every time is kept relative to the model's "now", and one long past cut to one that acts alike,
//! so the states are finite.
//!
//! **Faults**, one at most a run: a process crashes, a step of one is slow (its start, its engine's
//! stop, what runs out at its end; its engine's start or restart in a run of its own),
//! or its engine fails to start.
//!
//! **What's checked**, by name below, each from a written rule: one service per data dir (the lock,
//! #1116), connected only to a current service of the client's own build, a stop that ends, a
//! service with a client never stopping by itself (ADR 0001), and a client that wants a service has
//! one within a bound whenever nothing but a crash went wrong (a dead process's lock never keeps a
//! new one out). [docs/research/formal-checks.md](../../../docs/research/formal-checks.md) says what
//! it found.

use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use client::connection::{self as link, Build, Command as LinkCommand, Do as Act, Event as LinkEvent, Observed as Seen, Step};
use stateright::{Checker, Model, Property};

use crate::lifetime::{self, Admit, Needs};

/// How long `acquire_lock` tries for the data dir's lock: a literal there.
const LOCK_WITHIN: Duration = Duration::from_secs(5);
/// Services started in a run, at most: past it the run isn't explored further.
const MAX_SPAWNS: u8 = 3;
/// What waits for a busy loop, at most: past it the run isn't explored further.
const MAX_QUEUED: usize = 4;
/// How many times a slow stop says it got further.
const RISES: u8 = 1;
/// The most steps without the clock moving: none of the steps loops.
const STEPS_AT_ONCE: u8 = 40;

const LOCK_DIES: &str = "no lock is held by a process that's gone";
const ONE_SERVICE: &str = "one service per data dir: one holds the lock, from taking it until it's gone, and only it is on the socket";
const CURRENT: &str = "a client is connected only to the data dir's service, of its own build";
const STOP_ENDS: &str = "a service asked to stop, or stopping, is gone within STOP_WITHIN of its last progress, and what runs out after";
const STOPPING_REFUSES: &str = "a stopping service never answers a hello as itself";
const ASKER_NEVER_MEETS_IT: &str = "a client whose Shutdown was answered never meets that service answering again";
const STARTS_ON_NONE: &str = "a client starts a service only once it saw none holding the data dir (ADR 0001)";
const STARTS: &str = "a service that took the lock gets on the socket, unless it crashes: nothing a dead one left keeps it out";
const ASKED_REFUSES: &str = "a service asked to stop never again answers a hello as itself";
const NOT_WHILE_USED: &str = "a service with a client connected never stops by itself (ADR 0001)";
const HAS_ONE: &str =
    "a client that wants a service has one of its build, or is outdated, within WAITS_WITHIN, when nothing but a crash went wrong";
const AT_REST: &str = "at rest, every client that wants a service is connected or outdated, and every service has a client";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum B {
    Old,
    New,
}

/// The real lifetime, hashed (it doesn't derive `Hash`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Life(lifetime::State);

impl Hash for Life {
    fn hash<H: Hasher>(&self, h: &mut H) {
        use lifetime::State::*;
        match &self.0 {
            Starting => 0u8.hash(h),
            Idle { since } => (1u8, since).hash(h),
            Serving { clients } => (2u8, clients).hash(h),
            Restarting { clients, stop } => (3u8, clients, stop).hash(h),
            Stopping => 4u8.hash(h),
            Exiting => 5u8.hash(h),
        }
    }
}

/// What reaches `main`'s loop from outside: a connection opening or closing, a Shutdown (a
/// client's, or SIGTERM).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Ev {
    Opened,
    Closed,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Phase {
    /// `acquire_lock`: until then, else it exits without it.
    Locking {
        until: Instant,
    },
    /// The lock held; the build id, the settings, the signals: not on the socket yet.
    Preparing,
    /// On the socket: `main`'s loop, and what came while it was busy, not yet decided.
    Up {
        life: Life,
        queued: Vec<Ev>,
    },
    /// The loop is over and the socket gone: what still runs, until then at most.
    Draining {
        until: Instant,
    },
    Gone,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Proc {
    build: B,
    phase: Phase,
    /// Holds the data dir's lock.
    locked: bool,
    /// Has taken it.
    took: bool,
    /// Its step takes as long as it likes: a fault.
    slow: bool,
    /// Since when it's been asked to stop or stopping, or its stop last made progress.
    asked: Option<Instant>,
    /// Its stop's watchdog: since the stop began or last made progress.
    watch: Option<Instant>,
    rises: u8,
    /// Has been on the socket.
    bound: bool,
}

impl Proc {
    fn new(build: B, phase: Phase) -> Self {
        let up = matches!(phase, Phase::Up { .. });
        Proc { build, phase, locked: up, took: up, slow: false, asked: None, watch: None, rises: 0, bound: up }
    }

    fn up(build: B, life: lifetime::State) -> Self {
        Self::new(build, Phase::Up { life: Life(life), queued: Vec::new() })
    }

    fn life(&self) -> Option<&lifetime::State> {
        match &self.phase {
            Phase::Up { life, .. } => Some(&life.0),
            Phase::Locking { .. } | Phase::Preparing | Phase::Draining { .. } | Phase::Gone => None,
        }
    }

    /// Up and answering: not refusing every request as it stops.
    fn admits(&self) -> bool {
        self.life().is_some_and(|life| lifetime::admit(life, Needs::Nothing) != Admit::Refused(proto::Refusal::Stopping))
    }

    fn alive(&self) -> bool {
        self.phase != Phase::Gone
    }

    /// What its loop carries out now, when that's the engine's restart or stop.
    fn busy(&self) -> Option<lifetime::Do> {
        match lifetime::next(self.life()?) {
            Some(act @ (lifetime::Do::RestartEngine | lifetime::Do::StopEngine)) => Some(act),
            Some(lifetime::Do::WakeAt(_)) | None => None,
        }
    }
}

/// What's at the socket's path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Sock {
    None,
    /// Left by a process that crashed: connecting is refused.
    Stale,
    By(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Who {
    /// Not opened yet.
    Off,
    On,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Client {
    who: Who,
    /// The build it hashed at its start.
    ours: B,
    link: link::State,
    /// The process its kept connection goes to: connected, or the hello a Shutdown is sent on.
    on: Option<usize>,
    /// A Shutdown under way: answered once that service refuses or goes, or at this time.
    call: Option<Instant>,
    /// How long it has wanted a service without one (cut past the bound).
    waited: Duration,
    retried: bool,
    /// The service whose answer to its Shutdown it last had.
    answered: Option<usize>,
}

impl Client {
    fn new(who: Who, ours: B, link: link::State, on: Option<usize>) -> Self {
        Client { who, ours, link, on, call: None, waited: Duration::ZERO, retried: false, answered: None }
    }

    fn connected(&self) -> bool {
        matches!(self.link, link::State::Connected { .. })
    }

    fn wants(&self) -> bool {
        self.who == Who::On
    }

    fn served(&self) -> bool {
        matches!(self.link, link::State::Connected { .. } | link::State::Outdated)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Fault {
    Crash,
    Slow,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct World {
    procs: Vec<Proc>,
    socket: Sock,
    clients: Vec<Client>,
    installed: B,
    can_update: bool,
    fault: Option<Fault>,
    spawns: u8,
    at_once: u8,
    broke: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    /// The client carries out what its connection asks now, or hears its deadline.
    Client(usize),
    /// Its Shutdown is answered: the service refused or went.
    Closes(usize),
    /// Connected, its connection closed: the service refuses or went.
    Notices(usize),
    Retry(usize),
    Quit(usize),
    Launch(usize),
    /// Phantom is updated: the build installed is the new one.
    Update,
    Locks(usize),
    Binds(usize),
    Restarted(usize, bool),
    Stopped(usize),
    Rises(usize),
    Exits(usize),
    Crash(usize),
    Slow(usize),
    /// The clock moves to the next deadline anyone has.
    Pass,
}

/// The machines' own times, read from them.
#[derive(Debug, Clone, Copy)]
struct Times {
    idle: Duration,
    stable: Duration,
    terminate: Duration,
    start: Duration,
    retry: Duration,
}

impl Times {
    fn read(now: Instant) -> Self {
        let Some(lifetime::Do::WakeAt(wake)) = lifetime::next(&lifetime::State::Idle { since: now }) else { unreachable!("idle wakes") };
        let heard = |state: &link::State, what: Seen, at: Instant| hear(state, what, at);
        let deadline = |s: &link::State| match s {
            link::State::Replacing { deadline, .. }
            | link::State::Terminating { deadline, .. }
            | link::State::Ending { deadline, .. }
            | link::State::Spawning { deadline, .. } => *deadline,
            other => unreachable!("no deadline in {other:?}"),
        };
        let spawning = heard(&link::State::Connecting, Seen::Gone, now);
        let asked = link::State::Replacing { deadline: now, step: Step::LookAt(now), asked: true, progress: None };
        let terminating = heard(&asked, Seen::Tick, deadline(&asked));
        let lost = heard(&spawning, Seen::Tick, deadline(&spawning));
        let link::State::Lost { retry_at, .. } = lost else { unreachable!("a start that didn't answer is lost") };
        // The shortest connection that, closing, is restarted rather than lost.
        let stable = (0..=600u64)
            .map(|tenths| Duration::from_millis(tenths * 100))
            .find(|d| !matches!(heard(&link::State::Connected { since: now }, Seen::Closed, now + *d), link::State::Lost { .. }))
            .expect("a connection becomes stable");
        Times {
            idle: wake - now,
            stable,
            terminate: deadline(&terminating) - deadline(&asked),
            start: deadline(&spawning) - now,
            retry: retry_at - deadline(&spawning),
        }
    }
}

fn hear(state: &link::State, what: Seen, at: Instant) -> link::State {
    link::decide(state, &LinkEvent::Observed { what, at }).expect("observations are never refused")
}

/// The deadline of a wait that's looking: one that acts (asks, tells, starts) does so first, and
/// hears the time only after.
fn looking(state: &link::State) -> Option<Instant> {
    match state {
        link::State::Replacing { step: Step::LookAt(_), .. }
        | link::State::Terminating { step: Step::LookAt(_), .. }
        | link::State::Ending { step: Step::LookAt(_), .. }
        | link::State::Spawning { step: Step::LookAt(_), .. } => deadline(state),
        link::State::Replacing { step: Step::Act, .. }
        | link::State::Terminating { step: Step::Act, .. }
        | link::State::Ending { step: Step::Act, .. }
        | link::State::Spawning { step: Step::Act, .. }
        | link::State::Connecting
        | link::State::Stuck { .. }
        | link::State::Silent { .. }
        | link::State::Connected { .. }
        | link::State::Lost { .. }
        | link::State::Outdated => None,
    }
}

fn deadline(state: &link::State) -> Option<Instant> {
    match state {
        link::State::Replacing { deadline, .. }
        | link::State::Terminating { deadline, .. }
        | link::State::Ending { deadline, .. }
        | link::State::Spawning { deadline, .. } => Some(*deadline),
        link::State::Connecting
        | link::State::Stuck { .. }
        | link::State::Silent { .. }
        | link::State::Connected { .. }
        | link::State::Lost { .. }
        | link::State::Outdated => None,
    }
}

/// The lifecycle: every world, and what's checked.
struct Lifecycle {
    now: Instant,
    times: Times,
    /// An engine's start or restart may be slow: in a run of its own (#1308).
    slow_restarts: bool,
    /// [`ASKED_REFUSES`] is checked: in a run of its own (#1308).
    asked_refuses: bool,
    /// The longest a client may wait: [`HAS_ONE`].
    waits_within: Duration,
}

impl Lifecycle {
    fn new(slow_restarts: bool, asked_refuses: bool) -> Self {
        let now = Instant::now() + Duration::from_secs(3600);
        let times = Times::read(now);
        // Two ways in a row at most: one that ends lost (a start that lost the race, a connection
        // that closed early), its retry, and one through the longest replace: asked, told to quit,
        // started.
        let way = link::REPLACE_WITHIN + times.terminate + times.start;
        let waits_within = 2 * way + times.retry + LOCK_WITHIN;
        Lifecycle { now, times, slow_restarts, asked_refuses, waits_within }
    }

    fn worlds(&self) -> Vec<World> {
        let now = self.now;
        let world = |procs: Vec<Proc>, clients: Vec<Client>, installed, can_update| {
            let socket = procs.iter().position(|p| matches!(p.phase, Phase::Up { .. })).map_or(Sock::None, Sock::By);
            World { procs, socket, clients, installed, can_update, fault: None, spawns: 0, at_once: 0, broke: None }
        };
        let fresh = |ours| Client::new(Who::On, ours, link::State::Connecting, None);
        let off = Client::new(Who::Off, B::New, link::State::Connecting, None);
        let connected = |ours| Client::new(Who::On, ours, link::State::Connected { since: now - self.times.stable }, Some(0));
        let mut worlds = vec![
            // Two starts racing.
            world(vec![], vec![fresh(B::New), fresh(B::New)], B::New, false),
            // A crash, a slow start, one client.
            world(vec![], vec![fresh(B::New)], B::New, false),
        ];
        // Phantom updated: the old service, idle or starting its engine, made way for the new app.
        for life in [lifetime::State::Idle { since: now }, lifetime::State::Restarting { clients: 0, stop: false }] {
            worlds.push(world(vec![Proc::up(B::Old, life)], vec![fresh(B::New)], B::New, false));
        }
        // The old app still open, on its service, while Phantom is updated and the new one opened.
        worlds.push(world(
            vec![Proc::up(B::Old, lifetime::State::Serving { clients: 1 })],
            vec![connected(B::Old), off.clone()],
            B::Old,
            true,
        ));
        // The old app starting its service as Phantom is updated and the new one opened.
        worlds.push(world(vec![], vec![fresh(B::Old), off], B::Old, true));
        worlds
    }

    /// What the client `c` would hear from a hello now, and the process its kept connection goes to.
    fn hello(&self, w: &World, c: usize) -> (Seen, Option<usize>) {
        if let Sock::By(p) = w.socket
            && let Some(life) = w.procs[p].life()
        {
            return match lifetime::admit(life, Needs::Nothing) {
                Admit::Now | Admit::Wait => (Seen::Hello { build: Self::which(w, c, w.procs[p].build) }, Some(p)),
                Admit::Refused(_) => (Seen::Going { progress: Some(w.procs[p].rises.into()) }, None),
            };
        }
        (Self::held(w), None)
    }

    /// With nothing on the socket: going while a live process holds the lock, else gone.
    fn held(w: &World) -> Seen {
        if w.procs.iter().any(|p| p.locked) { Seen::Going { progress: None } } else { Seen::Gone }
    }

    /// Which build `build` is to client `c`, against the one installed now.
    fn which(w: &World, c: usize, build: B) -> Build {
        if build == w.clients[c].ours {
            Build::Ours
        } else if build == w.installed {
            Build::Updated
        } else {
            Build::Other
        }
    }

    fn norm(&self, state: link::State) -> link::State {
        let now = self.now;
        let step = |s: Step| match s {
            Step::Act => Step::Act,
            Step::LookAt(_) => Step::LookAt(now),
        };
        match state {
            link::State::Replacing { deadline, step: s, asked, progress } => {
                link::State::Replacing { deadline, step: step(s), asked, progress }
            }
            link::State::Terminating { deadline, step: s } => link::State::Terminating { deadline, step: step(s) },
            link::State::Ending { deadline, step: s, asked } => link::State::Ending { deadline, step: step(s), asked },
            link::State::Spawning { deadline, step: s } => link::State::Spawning { deadline, step: step(s) },
            link::State::Connecting
            | link::State::Stuck { .. }
            | link::State::Silent { .. }
            | link::State::Connected { .. }
            | link::State::Lost { .. }
            | link::State::Outdated => state,
        }
    }

    /// What client `c` does now, if anything must be done before the clock moves.
    fn client_due(&self, w: &World, c: usize) -> bool {
        let client = &w.clients[c];
        if !client.wants() || client.call.is_some() {
            return false;
        }
        // Its deadline passed: it hears the time before it looks again (`pass`).
        if looking(&client.link).is_some_and(|d| d <= self.now) {
            return false;
        }
        match link::next(&client.link, self.now) {
            Some(Act::Wait(_)) | None => false,
            Some(Act::Hello) if deadline(&client.link).is_some() => {
                // A look: only one that sees something new.
                let (seen, _) = self.hello(w, c);
                self.norm(hear(&client.link, seen, self.now)) != client.link
            }
            Some(Act::Hello | Act::Shutdown | Act::Signal { .. } | Act::Spawn) => true,
        }
    }

    fn timers(&self, w: &World) -> Vec<Instant> {
        let t = self.times;
        let mut at = Vec::new();
        for p in &w.procs {
            match &p.phase {
                Phase::Locking { until } if !p.locked => at.push(*until),
                Phase::Up { life: Life(lifetime::State::Idle { since }), .. } => at.push(*since + t.idle),
                Phase::Up { .. } if Self::watchdog(p).is_some() => at.extend(Self::watchdog(p)),
                Phase::Draining { until } if p.slow => at.push(*until),
                Phase::Locking { .. } | Phase::Preparing | Phase::Up { .. } | Phase::Draining { .. } | Phase::Gone => {}
            }
        }
        // The moment a stop that hasn't ended breaks STOP_ENDS: so the clock gets there with no one else
        // waiting.
        let late = proto::STOP_WITHIN + super::RUNS_OUT_WITHIN + Duration::from_millis(100);
        at.extend(w.procs.iter().filter(|p| p.alive()).filter_map(|p| p.asked.map(|a| a + late)).filter(|t| *t > self.now));
        for c in w.clients.iter().filter(|c| c.wants()) {
            if let Some(until) = c.call {
                at.push(until);
                continue;
            }
            match &c.link {
                link::State::Lost { retry_at, .. } => at.push(*retry_at),
                link::State::Connected { since } if *since + t.stable > self.now => at.push(*since + t.stable),
                s => at.extend(looking(s)),
            }
        }
        at
    }

    fn due(&self, w: &World) -> Vec<Action> {
        let mut due = Vec::new();
        for (c, client) in w.clients.iter().enumerate() {
            if self.client_due(w, c) {
                due.push(Action::Client(c));
            }
            if client.wants() && client.call.is_some() && client.on.is_none_or(|p| !w.procs[p].admits()) {
                due.push(Action::Closes(c));
            }
            if client.wants() && client.connected() && client.on.is_none_or(|p| !w.procs[p].admits()) {
                due.push(Action::Notices(c));
            }
        }
        let free = !w.procs.iter().any(|p| p.locked);
        for (i, p) in w.procs.iter().enumerate() {
            match &p.phase {
                Phase::Locking { .. } if free => due.push(Action::Locks(i)),
                Phase::Preparing if !p.slow => due.push(Action::Binds(i)),
                Phase::Up { .. } if !p.slow => match p.busy() {
                    Some(lifetime::Do::RestartEngine) => due.push(Action::Restarted(i, true)),
                    Some(lifetime::Do::StopEngine) => due.push(Action::Stopped(i)),
                    Some(lifetime::Do::WakeAt(_)) | None => {}
                },
                Phase::Draining { .. } if !p.slow => due.push(Action::Exits(i)),
                Phase::Locking { .. } | Phase::Preparing | Phase::Up { .. } | Phase::Draining { .. } | Phase::Gone => {}
            }
        }
        if self.timers(w).iter().any(|t| *t <= self.now) {
            due.push(Action::Pass);
        }
        due
    }

    /// `ev` reaches process `p`'s loop: decided now, or once the loop is done with the engine.
    fn deliver(&self, w: &mut World, p: usize, ev: Ev) {
        if ev == Ev::Shutdown && w.procs[p].life().is_some() {
            w.procs[p].asked.get_or_insert(self.now);
        }
        if let Phase::Up { queued, .. } = &mut w.procs[p].phase {
            queued.push(ev);
        }
        self.settle(w, p);
    }

    /// Process `p`'s loop goes on: what's queued decided while it isn't busy with the engine, and its
    /// end carried out.
    fn settle(&self, w: &mut World, p: usize) {
        let now = self.now;
        loop {
            let proc = &mut w.procs[p];
            // A stop is watched from its start, or from a Shutdown during the engine's start or
            // restart.
            let stops = matches!(proc.life(), Some(lifetime::State::Stopping | lifetime::State::Restarting { stop: true, .. }));
            if stops && proc.watch.is_none() {
                proc.watch = Some(now);
                proc.asked.get_or_insert(now);
            }
            // While it stops the engine; during a start or restart what comes is decided.
            if proc.busy() == Some(lifetime::Do::StopEngine) {
                return;
            }
            let Phase::Up { life, queued } = &mut proc.phase else { return };
            if life.0 == lifetime::State::Exiting {
                // The socket goes last.
                if w.socket == Sock::By(p) {
                    w.socket = Sock::None;
                }
                proc.phase = Phase::Draining { until: now + super::RUNS_OUT_WITHIN };
                proc.slow = false;
                return;
            }
            if queued.is_empty() {
                return;
            }
            let event = match queued.remove(0) {
                Ev::Opened => lifetime::Event::Observed { what: lifetime::Observed::Opened, at: now },
                Ev::Closed => lifetime::Event::Observed { what: lifetime::Observed::Closed, at: now },
                Ev::Shutdown => lifetime::Event::Command(lifetime::Command::Shutdown),
            };
            if let Ok(next) = lifetime::decide(&life.0, &event) {
                life.0 = next;
            }
        }
    }

    fn observe(&self, w: &mut World, p: usize, what: lifetime::Observed) {
        let proc = &mut w.procs[p];
        let restarted = matches!(what, lifetime::Observed::EngineRestarted { .. });
        if let Phase::Up { life, .. } = &mut proc.phase {
            life.0 = lifetime::decide(&life.0, &lifetime::Event::Observed { what, at: self.now }).expect("observed");
        }
        if restarted && proc.watch.take().is_some() {
            // The restart's watchdog is over; the stop's starts afresh, the restart's end its progress.
            proc.asked = Some(self.now);
        }
        proc.slow = false;
        self.settle(w, p);
    }

    /// When the stop's watchdog exits the process: a stop that sticks (a slow one, or a slow engine
    /// start or restart once asked to stop), no progress for `STOP_WITHIN`.
    fn watchdog(p: &Proc) -> Option<Instant> {
        match p.life() {
            Some(lifetime::State::Stopping | lifetime::State::Restarting { stop: true, .. }) if p.slow => {
                p.watch.map(|at| at + proto::STOP_WITHIN)
            }
            Some(_) | None => None,
        }
    }

    /// Process `p` is gone: by `crash`, or by itself.
    fn gone(w: &mut World, p: usize, crash: bool) {
        let proc = &mut w.procs[p];
        if proc.took && !proc.bound && !crash {
            w.broke = w.broke.or(Some(STARTS));
        }
        proc.phase = Phase::Gone;
        proc.locked = false;
        proc.slow = false;
    }

    /// Client `c` hears `seen`, and what changes with it: the connection it keeps, and the
    /// service's count of open connections.
    fn client_hears(&self, w: &mut World, c: usize, seen: Seen, on: Option<usize>) {
        let before = w.clients[c].clone();
        if let (Seen::Hello { .. }, Some(p)) = (&seen, on) {
            let stopping = matches!(
                w.procs[p].life(),
                Some(lifetime::State::Stopping | lifetime::State::Exiting | lifetime::State::Restarting { stop: true, .. })
            );
            if stopping {
                w.broke = w.broke.or(Some(STOPPING_REFUSES));
            }
            if before.answered == Some(p) {
                w.broke = w.broke.or(Some(ASKER_NEVER_MEETS_IT));
            }
        }
        let starts = matches!(seen, Seen::Gone);
        let after = self.norm(hear(&before.link, seen, self.now));
        if matches!(after, link::State::Spawning { step: Step::Act, .. }) && !matches!(before.link, link::State::Spawning { .. }) && !starts
        {
            w.broke = w.broke.or(Some(STARTS_ON_NONE));
        }
        let keeps = matches!(after, link::State::Connected { .. }) || link::next(&after, self.now) == Some(Act::Shutdown);
        let on_after = if before.connected() && matches!(after, link::State::Connected { .. }) {
            before.on
        } else if keeps {
            on.or(before.on)
        } else {
            None
        };
        if before.connected()
            && !matches!(after, link::State::Connected { .. })
            && let Some(p) = before.on
        {
            self.deliver(w, p, Ev::Closed);
        }
        if !before.connected()
            && matches!(after, link::State::Connected { .. })
            && let Some(p) = on_after
        {
            self.deliver(w, p, Ev::Opened);
        }
        let client = &mut w.clients[c];
        client.link = after;
        client.on = on_after;
        if client.served() {
            client.waited = Duration::ZERO;
        }
    }

    /// Client `c` carries out what its connection asks now.
    fn client_acts(&self, w: &mut World, c: usize) {
        let now = self.now;
        let on = w.clients[c].on;
        match link::next(&w.clients[c].link, now) {
            Some(Act::Hello) => {
                let (seen, on) = self.hello(w, c);
                self.client_hears(w, c, seen, on);
            }
            Some(Act::Shutdown) => {
                if let Some(p) = on.filter(|p| w.procs[*p].life().is_some()) {
                    self.deliver(w, p, Ev::Shutdown);
                }
                w.clients[c].call = Some(now + link::REPLACE_WITHIN);
            }
            Some(Act::Signal { force: false }) => {
                // Said hello to first: one that answers as ours or the build installed since is left.
                let (seen, on) = self.hello(w, c);
                match (seen, w.socket) {
                    (Seen::Hello { build: build @ (Build::Ours | Build::Updated) }, _) => {
                        self.client_hears(w, c, Seen::Hello { build }, on)
                    }
                    (Seen::Hello { .. } | Seen::Going { progress: Some(_) }, Sock::By(p)) => {
                        // SIGTERM: `main`'s loop reads it as a Shutdown.
                        self.deliver(w, p, Ev::Shutdown);
                        self.client_hears(w, c, Seen::Signalled, None);
                    }
                    (seen, _) => self.client_hears(w, c, seen, None),
                }
            }
            Some(Act::Spawn) => {
                w.procs.push(Proc::new(w.installed, Phase::Locking { until: now + LOCK_WITHIN }));
                w.spawns += 1;
                self.client_hears(w, c, Seen::Spawned, None);
            }
            Some(Act::Signal { force: true }) => unreachable!("nobody presses Restart service here"),
            Some(Act::Wait(_)) | None => unreachable!("not due"),
        }
    }

    /// The clock moves to the next deadline anyone has, and whoever has it hears it.
    fn pass(&self, w: &mut World) {
        let Some(at) = self.timers(w).into_iter().min() else { return };
        let by = at.saturating_duration_since(self.now);
        self.shift(w, by);
        for client in w.clients.iter_mut().filter(|c| c.wants() && !c.served()) {
            client.waited = (client.waited + by).min(self.waits_within + Duration::from_secs(1));
        }
        if !by.is_zero() {
            w.at_once = 0;
        }
        // Every deadline is now at or before now: it's heard now.
        let now = self.now;
        let t = self.times;
        for p in 0..w.procs.len() {
            let proc = &w.procs[p];
            let watchdog = Self::watchdog(proc).is_some_and(|at| at <= now);
            match proc.phase.clone() {
                // `acquire_lock` gave up: another service holds the data dir.
                Phase::Locking { until } if until <= now && !proc.locked => Self::gone(w, p, false),
                Phase::Up { life: Life(lifetime::State::Idle { since }), .. } if since + t.idle <= now => {
                    let in_use = w.clients.iter().any(|c| c.wants() && c.connected() && c.on == Some(p));
                    if let Phase::Up { life, .. } = &mut w.procs[p].phase {
                        life.0 = lifetime::decide(&life.0, &lifetime::Event::Observed { what: lifetime::Observed::Tick, at: now })
                            .expect("observed");
                        if life.0 == lifetime::State::Stopping && in_use {
                            w.broke = w.broke.or(Some(NOT_WHILE_USED));
                        }
                    }
                    self.settle(w, p);
                }
                // The watchdog: the socket removed, and out.
                Phase::Up { .. } if watchdog => {
                    if w.socket == Sock::By(p) {
                        w.socket = Sock::None;
                    }
                    Self::gone(w, p, false);
                }
                Phase::Draining { until } if proc.slow && until <= now => Self::gone(w, p, false),
                Phase::Locking { .. } | Phase::Preparing | Phase::Up { .. } | Phase::Draining { .. } | Phase::Gone => {}
            }
        }
        for c in 0..w.clients.len() {
            let client = &w.clients[c];
            if !client.wants() {
                continue;
            }
            if let Some(until) = client.call {
                if until <= now {
                    w.clients[c].call = None;
                    self.client_hears(w, c, Seen::Closed, None);
                }
                continue;
            }
            let due = match &client.link {
                link::State::Lost { retry_at, .. } => *retry_at <= now,
                s => looking(s).is_some_and(|d| d <= now),
            };
            if due {
                self.client_hears(w, c, Seen::Tick, None);
            }
        }
    }

    /// `state` with every time moved back by `by`, a time past cut to the one that acts alike.
    fn shift_link(state: link::State, by: Duration, now: Instant, t: Times) -> link::State {
        let back = |x: Instant, floor: Instant| x.checked_sub(by).map_or(floor, |x| x.max(floor));
        let step = |s: Step| match s {
            Step::Act => Step::Act,
            Step::LookAt(at) => Step::LookAt(back(at, now)),
        };
        match state {
            link::State::Replacing { deadline, step: s, asked, progress } => {
                link::State::Replacing { deadline: back(deadline, now), step: step(s), asked, progress }
            }
            link::State::Terminating { deadline, step: s } => link::State::Terminating { deadline: back(deadline, now), step: step(s) },
            link::State::Ending { deadline, step: s, asked } => link::State::Ending { deadline: back(deadline, now), step: step(s), asked },
            link::State::Spawning { deadline, step: s } => link::State::Spawning { deadline: back(deadline, now), step: step(s) },
            link::State::Connected { since } => link::State::Connected { since: back(since, now - t.stable) },
            link::State::Lost { why, retry_at } => link::State::Lost { why, retry_at: back(retry_at, now) },
            link::State::Connecting | link::State::Stuck { .. } | link::State::Silent { .. } | link::State::Outdated => state,
        }
    }

    /// Every time in `w` moved back by `by`.
    fn shift(&self, w: &mut World, by: Duration) {
        let now = self.now;
        let t = self.times;
        let back = |x: Instant, floor: Instant| x.checked_sub(by).map_or(floor, |x| x.max(floor));
        let long_ago = now - proto::STOP_WITHIN - super::RUNS_OUT_WITHIN - Duration::from_secs(1);
        for p in &mut w.procs {
            match &mut p.phase {
                Phase::Locking { until } | Phase::Draining { until } => *until = back(*until, now),
                Phase::Up { life: Life(lifetime::State::Idle { since }), .. } => *since = back(*since, now - t.idle),
                Phase::Up { .. } | Phase::Preparing | Phase::Gone => {}
            }
            p.asked = p.asked.map(|a| back(a, long_ago));
            p.watch = p.watch.map(|a| back(a, now - proto::STOP_WITHIN));
        }
        for c in &mut w.clients {
            c.link = self.norm(Self::shift_link(c.link.clone(), by, now, t));
            c.call = c.call.map(|u| back(u, now));
        }
    }

    /// Gone processes nothing points to are dropped, and the rest renumbered, so equal worlds are equal.
    fn compact(w: &mut World) {
        let mut keep: Vec<bool> = w.procs.iter().map(|p| p.alive() || p.locked).collect();
        for c in &w.clients {
            if let Some(p) = c.on {
                keep[p] = true;
            }
        }
        if let Sock::By(p) = w.socket {
            keep[p] = true;
        }
        let mut index = Vec::with_capacity(keep.len());
        let mut n = 0;
        for k in &keep {
            index.push(n);
            n += usize::from(*k);
        }
        let mut i = 0;
        w.procs.retain(|_| {
            i += 1;
            keep[i - 1]
        });
        for c in &mut w.clients {
            c.on = c.on.map(|p| index[p]);
            c.answered = c.answered.filter(|p| keep[*p]).map(|p| index[p]);
        }
        if let Sock::By(p) = w.socket {
            w.socket = Sock::By(index[p]);
        }
    }

    fn check(&self, w: &mut World) {
        let now = self.now;
        let locked: Vec<usize> = (0..w.procs.len()).filter(|p| w.procs[*p].locked).collect();
        let one = locked.len() <= 1
            && w.procs.iter().all(|p| !p.took || p.locked || !p.alive())
            && match w.socket {
                Sock::By(p) => w.procs[p].locked,
                Sock::None | Sock::Stale => true,
            };
        if !one {
            w.broke = w.broke.or(Some(ONE_SERVICE));
        }
        if w.procs.iter().any(|p| p.locked && !p.alive()) {
            w.broke = w.broke.or(Some(LOCK_DIES));
        }
        for c in w.clients.iter().filter(|c| c.wants() && c.connected()) {
            let ok = c.on.is_some_and(|p| {
                let proc = &w.procs[p];
                proc.build == c.ours && (!proc.admits() || (proc.locked && w.socket == Sock::By(p)))
            });
            if !ok {
                w.broke = w.broke.or(Some(CURRENT));
            }
        }
        let bound = proto::STOP_WITHIN + super::RUNS_OUT_WITHIN;
        if w.procs.iter().any(|p| p.alive() && p.asked.is_some_and(|a| a + bound < now)) {
            w.broke = w.broke.or(Some(STOP_ENDS));
        }
    }
}

impl Model for Lifecycle {
    type State = World;
    type Action = Action;

    fn init_states(&self) -> Vec<World> {
        self.worlds()
    }

    fn actions(&self, w: &World, actions: &mut Vec<Action>) {
        if w.broke.is_some() || w.at_once > STEPS_AT_ONCE {
            return;
        }
        let due = self.due(w);
        let nothing_due = due.is_empty();
        actions.extend(due);
        for (c, client) in w.clients.iter().enumerate() {
            match client.who {
                Who::Off => actions.push(Action::Launch(c)),
                Who::On => {
                    if matches!(client.link, link::State::Stuck { .. }) && !client.retried {
                        actions.push(Action::Retry(c));
                    }
                    let settled = matches!(
                        client.link,
                        link::State::Connected { .. } | link::State::Stuck { .. } | link::State::Lost { .. } | link::State::Outdated
                    );
                    if settled && client.call.is_none() {
                        actions.push(Action::Quit(c));
                    }
                }
                Who::Quit => {}
            }
        }
        if w.can_update {
            actions.push(Action::Update);
        }
        for (i, p) in w.procs.iter().enumerate() {
            let slowable = match &p.phase {
                Phase::Preparing | Phase::Draining { .. } => true,
                Phase::Up { .. } => match p.busy() {
                    Some(lifetime::Do::StopEngine) => true,
                    Some(lifetime::Do::RestartEngine) => self.slow_restarts,
                    Some(lifetime::Do::WakeAt(_)) | None => false,
                },
                Phase::Locking { .. } | Phase::Gone => false,
            };
            if p.slow {
                // A slow step ends when it likes, or goes on.
                match &p.phase {
                    Phase::Preparing => actions.push(Action::Binds(i)),
                    Phase::Up { .. } => match p.busy() {
                        Some(lifetime::Do::RestartEngine) => actions.push(Action::Restarted(i, true)),
                        Some(lifetime::Do::StopEngine) => {
                            actions.push(Action::Stopped(i));
                            if p.rises < RISES {
                                actions.push(Action::Rises(i));
                            }
                        }
                        Some(lifetime::Do::WakeAt(_)) | None => {}
                    },
                    Phase::Draining { .. } => actions.push(Action::Exits(i)),
                    Phase::Locking { .. } | Phase::Gone => {}
                }
            }
            if w.fault.is_none() {
                if p.alive() {
                    actions.push(Action::Crash(i));
                }
                if slowable && !p.slow {
                    actions.push(Action::Slow(i));
                }
                if p.busy() == Some(lifetime::Do::RestartEngine) {
                    actions.push(Action::Restarted(i, false));
                }
            }
        }
        if nothing_due && !self.timers(w).is_empty() {
            actions.push(Action::Pass);
        }
    }

    fn next_state(&self, w: &World, action: Action) -> Option<World> {
        let mut w = w.clone();
        match action {
            Action::Client(c) => self.client_acts(&mut w, c),
            Action::Closes(c) => {
                w.clients[c].call = None;
                w.clients[c].answered = w.clients[c].on;
                self.client_hears(&mut w, c, Seen::Closed, None);
            }
            Action::Notices(c) => self.client_hears(&mut w, c, Seen::Closed, None),
            Action::Retry(c) => {
                let client = &mut w.clients[c];
                client.retried = true;
                client.link = link::decide(&client.link, &LinkEvent::Command(LinkCommand::Retry)).expect("a retry is never refused");
            }
            Action::Quit(c) => {
                let client = &mut w.clients[c];
                client.who = Who::Quit;
                let was = (client.connected(), client.on.take());
                if let (true, Some(p)) = was {
                    self.deliver(&mut w, p, Ev::Closed);
                }
            }
            Action::Launch(c) => {
                w.clients[c] = Client::new(Who::On, w.installed, link::State::Connecting, None);
            }
            Action::Update => {
                w.installed = B::New;
                w.can_update = false;
            }
            Action::Locks(p) => {
                let proc = &mut w.procs[p];
                proc.locked = true;
                proc.took = true;
                proc.phase = Phase::Preparing;
            }
            Action::Binds(p) => {
                // The socket removed, whatever left it, and bound.
                w.socket = Sock::By(p);
                let life = lifetime::decide(
                    &lifetime::State::Starting,
                    &lifetime::Event::Observed { what: lifetime::Observed::Ready, at: self.now },
                )
                .expect("observed");
                w.procs[p].phase = Phase::Up { life: Life(life), queued: Vec::new() };
                w.procs[p].bound = true;
                w.procs[p].slow = false;
                self.settle(&mut w, p);
            }
            Action::Restarted(p, ok) => {
                if !ok {
                    w.fault = Some(Fault::Fail);
                }
                self.observe(&mut w, p, lifetime::Observed::EngineRestarted { ok });
            }
            Action::Stopped(p) => self.observe(&mut w, p, lifetime::Observed::EngineStopped),
            Action::Rises(p) => {
                let proc = &mut w.procs[p];
                proc.rises += 1;
                proc.watch = Some(self.now);
                proc.asked = Some(self.now);
            }
            Action::Exits(p) => Self::gone(&mut w, p, false),
            Action::Crash(p) => {
                w.fault = Some(Fault::Crash);
                if w.socket == Sock::By(p) {
                    w.socket = Sock::Stale;
                }
                Self::gone(&mut w, p, true);
            }
            Action::Slow(p) => {
                w.fault = Some(Fault::Slow);
                w.procs[p].slow = true;
            }
            Action::Pass => self.pass(&mut w),
        }
        if self.asked_refuses {
            // A hello now finds one asked to stop answering as itself.
            if let Sock::By(p) = w.socket
                && w.procs[p].asked.is_some()
                && w.procs[p].admits()
            {
                w.broke = w.broke.or(Some(ASKED_REFUSES));
            }
        }
        // Reset by a move of the clock (`pass`).
        w.at_once = w.at_once.saturating_add(1);
        Self::compact(&mut w);
        self.check(&mut w);
        Some(w)
    }

    fn within_boundary(&self, w: &World) -> bool {
        // A loop busy for good (a slow stop) would queue what comes for ever.
        w.spawns <= MAX_SPAWNS && w.procs.iter().all(|p| !matches!(&p.phase, Phase::Up { queued, .. } if queued.len() > MAX_QUEUED))
    }

    fn properties(&self) -> Vec<Property<Self>> {
        let mut properties = vec![
            Property::always(ONE_SERVICE, |_, w: &World| w.broke != Some(ONE_SERVICE)),
            Property::always(LOCK_DIES, |_, w: &World| w.broke != Some(LOCK_DIES)),
            Property::always(STOPPING_REFUSES, |_, w: &World| w.broke != Some(STOPPING_REFUSES)),
            Property::always(ASKER_NEVER_MEETS_IT, |_, w: &World| w.broke != Some(ASKER_NEVER_MEETS_IT)),
            Property::always(STARTS_ON_NONE, |_, w: &World| w.broke != Some(STARTS_ON_NONE)),
            Property::always(STARTS, |_, w: &World| w.broke != Some(STARTS)),
            Property::always(CURRENT, |_, w: &World| w.broke != Some(CURRENT)),
            Property::always(STOP_ENDS, |_, w: &World| w.broke != Some(STOP_ENDS)),
            Property::always(NOT_WHILE_USED, |_, w: &World| w.broke != Some(NOT_WHILE_USED)),
            Property::always(HAS_ONE, |m: &Lifecycle, w: &World| {
                !matches!(w.fault, None | Some(Fault::Crash))
                    || w.clients
                        .iter()
                        .filter(|c| c.wants())
                        .all(|c| c.waited <= m.waits_within && !matches!(c.link, link::State::Stuck { .. }))
            }),
            Property::always(AT_REST, |m: &Lifecycle, w: &World| {
                let at_rest = w.broke.is_none() && m.due(w).is_empty() && m.timers(w).is_empty();
                !at_rest
                    || !matches!(w.fault, None | Some(Fault::Crash))
                    || (w.clients.iter().filter(|c| c.wants()).all(Client::served)
                        && (0..w.procs.len())
                            .filter(|p| w.procs[*p].alive())
                            .all(|p| w.clients.iter().any(|c| c.wants() && c.connected() && c.on == Some(p))))
            }),
            Property::always("the clock moves within STEPS_AT_ONCE steps", |_, w: &World| w.at_once <= STEPS_AT_ONCE),
            Property::sometimes("connected", |_, w: &World| w.clients.iter().any(Client::connected)),
            Property::sometimes("outdated", |_, w: &World| w.clients.iter().any(|c| c.link == link::State::Outdated)),
            Property::sometimes("an old service replaced: a client connected to the new one", |_, w: &World| {
                w.clients.iter().any(|c| c.connected() && c.ours == B::New) && w.procs.iter().any(|p| p.build == B::Old)
            }),
            Property::sometimes("a start that lost the race", |_, w: &World| {
                w.procs.iter().filter(|p| matches!(p.phase, Phase::Locking { .. })).count() >= 1 && w.procs.iter().any(|p| p.locked)
            }),
            Property::sometimes("connected again after a crash", |_, w: &World| {
                w.fault == Some(Fault::Crash) && w.clients.iter().any(Client::connected)
            }),
            Property::sometimes("a stale socket", |_, w: &World| w.socket == Sock::Stale),
            Property::sometimes("a slow stop", |_, w: &World| {
                w.procs.iter().any(|p| p.slow && p.life() == Some(&lifetime::State::Stopping))
            }),
            Property::sometimes("a stop's progress rises", |_, w: &World| w.procs.iter().any(|p| p.rises > 0)),
            Property::sometimes("an idle service stops", |_, w: &World| {
                w.procs.iter().any(|p| p.life() == Some(&lifetime::State::Stopping)) && w.clients.iter().all(|c| c.who != Who::On)
            }),
            Property::sometimes("a Shutdown during the engine's start or restart", |_, w: &World| {
                w.procs.iter().any(|p| matches!(p.life(), Some(lifetime::State::Restarting { stop: true, .. })))
            }),
            Property::sometimes("stuck", |_, w: &World| w.clients.iter().any(|c| matches!(c.link, link::State::Stuck { .. }))),
            Property::sometimes("lost", |_, w: &World| w.clients.iter().any(|c| matches!(c.link, link::State::Lost { .. }))),
        ];
        if self.asked_refuses {
            properties.push(Property::always(ASKED_REFUSES, |_, w: &World| w.broke != Some(ASKED_REFUSES)));
        }
        properties
    }
}

fn explore(slow_restarts: bool, asked_refuses: bool) {
    let model = Lifecycle::new(slow_restarts, asked_refuses);
    eprintln!("{:?}, waits within {:?}", model.times, model.waits_within);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let checker = model.checker().threads(threads).spawn_bfs().join();
    eprintln!("{} states, {} unique", checker.state_count(), checker.unique_state_count());
    checker.assert_properties();
}

/// Every state the processes and clients reach in every world has every property, and every
/// outcome is reached.
#[test]
fn the_lifecycle_explored_in_every_world_keeps_its_properties() {
    explore(false, false);
}

/// An engine's start or restart may be slow too: a Shutdown that comes meanwhile is watched, so the
/// stop ends even while it sticks (#1308).
#[test]
fn a_stop_asked_during_a_slow_engine_start_ends() {
    explore(true, false);
}

/// A service asked to stop never answers as itself again: a Shutdown during the engine's start or
/// restart is decided at once (#1308).
#[test]
fn a_service_asked_to_stop_never_answers_as_itself_again() {
    explore(false, true);
}
