//! The connection explored exhaustively (#617) with Stateright: every state the real [`decide`] and
//! [`next`] reach from Connecting, against every way a small world can answer, and the properties
//! every one of those states and steps must have. Where `tests.rs` draws worlds at random, this
//! visits all of them, and every order the world's answers can come in.
//!
//! **The world.** Whatever holds the data dir: nothing, or one service, of our build, the build
//! installed since, or another. One that's asked to stop goes (saying how far its stop has got, up
//! to [`RISES`] rises, or never saying), holds on (refuses hellos, never goes), or never hears
//! it (answers hello as before: the bug of #598). Told to quit, it goes or doesn't, or can't be told.
//! A start fails, exits before it holds the data dir, or starts a service of any build. While
//! connected, the service crashes, goes, or starts stopping on its own (ours finishing a Delete),
//! at once or after [`STABLE_AFTER`]. One may be silent at first, or fall silent as it starts (#1915): it stays so, answers, or
//! goes. Ended by force, a service goes or doesn't, or can't be ended, or wakes just before. The person may press Try again
//! or Restart service at any time.
//!
//! **Time.** The connection's own constants, unchanged: a look every [`TICK`], deadlines of
//! [`REPLACE_WITHIN`], [`TERMINATE_WITHIN`] and [`START_WITHIN`]. Only differences of time matter to
//! the machine, so every state is shifted to the same "now" after each step (and a time long past
//! is cut to the one that acts alike), which keeps the states finite. A world that answers nothing new
//! at a look (still stopping, still starting) stays so until the last look before the deadline:
//! something new comes at the first look of a wait or the last, not at each of the looks between,
//! which would multiply the states by the hundreds of looks in a wait and find nothing more.
//!
//! **What's checked**, by name below: the properties of #113 and #598 as invariants of every
//! state and step, and that a connection that isn't settled (connected, lost, stuck, silent or outdated)
//! settles within a bound of time (liveness, as a bounded wait: the clock moves on every look).
//! The `sometimes` properties say each outcome is reached at all, so none passes for want of a case.

use std::time::{Duration, Instant};

use stateright::{Checker, Model, Property};

use super::*;

/// How many times a stop that goes says it got further.
const RISES: u8 = 1;
/// The longest a connection is on its way, from Connecting to settled: each rise of a stop gives a
/// whole `REPLACE_WITHIN` again, then telling it to quit, then starting one, each to its deadline and
/// the look after.
const SETTLES_WITHIN: Duration = Duration::from_millis(
    (RISES as u64 + 1) * REPLACE_WITHIN.as_millis() as u64
        + TERMINATE_WITHIN.as_millis() as u64
        + START_WITHIN.as_millis() as u64
        + 6 * TICK.as_millis() as u64,
);
/// The most steps a connection takes without the clock moving: none of its waits is a loop.
const STEPS_AT_ONCE: u8 = 8;

/// What asking a service to stop does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum OnShutdown {
    /// It stops, then goes.
    Goes,
    /// It refuses hellos from then on, and never goes.
    HoldsOn,
    /// It never hears it, and answers hellos as before (#598: the Shutdown was never sent).
    Deaf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Phase {
    /// Doesn't answer yet (not holding the data dir, or not answering hello).
    Starting,
    /// Takes the connection and says nothing.
    Silent,
    /// Answers hello as its build.
    Up,
    /// Stopping: refuses hellos, saying how far its stop has got (`None`: a build before #625).
    Stopping { progress: Option<u64>, rises: u8, goes: bool },
}

/// The service holding the data dir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Service {
    build: Build,
    phase: Phase,
    on_shutdown: OnShutdown,
    /// Goes once told to quit.
    on_term: bool,
    /// Can be told to quit (this user's `phantom-service`).
    tellable: bool,
    /// How many times the connection went into Replacing to ask it to stop.
    asked: u8,
    /// Told to quit.
    told: bool,
}

impl Service {
    fn new(build: Build, phase: Phase) -> Self {
        Service { build, phase, on_shutdown: OnShutdown::Goes, on_term: true, tellable: true, asked: 0, told: false }
    }
}

/// A state of the explored system: the connection, its world, and what the properties need of the
/// way here. Every time in `link` is relative to [`Link::now`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Run {
    link: State,
    service: Option<Service>,
    /// How long the connection has been on its way since it was last settled (cut past the bound).
    unsettled: Duration,
    /// Steps since the clock last moved.
    at_once: u8,
    /// Services started since the connection was last settled.
    spawns: u8,
    /// When the last service was started, if less than `RETRY_AFTER` ago.
    spawned: Option<Instant>,
    /// The first property a step broke: the state is reported and goes no further.
    broke: Option<&'static str>,
}

#[derive(Debug, Clone, PartialEq)]
enum Action {
    /// What `next` asked for, carried out, and what came of it in the world.
    Answer { what: Observed, service: Option<Service>, quiet: bool },
    /// `next` said wait until then: the clock moves on, and the connection hears the time.
    Wait(Instant),
    /// Something happened to the service while connected, at once or after `STABLE_AFTER`.
    Trouble { what: Observed, service: Option<Service>, late: bool },
    /// The person pressed Try again (offered only when stuck or silent: elsewhere it changes nothing, a property).
    Retry,
    /// The person pressed Restart service (as above).
    Restart,
}

const ASKED_ONCE: &str = "a service is asked to make way once at most";
const TOLD_ONLY_IF_ASKED: &str = "only a service asked to stop is ever told to quit";
const SHUTDOWN_AFTER_HELLO: &str = "Shutdown goes only to a service that said hello as another build";
const ONE_SERVICE: &str = "a service is started only when none holds the data dir";
const SPAWNS_APART: &str = "services are started RETRY_AFTER apart";
const ONE_SPAWN_PER_WAY: &str = "one service started at most on each way to settled";
const STUCK_ONLY_BY_THE_PERSON: &str = "Stuck is left only by Try again or Restart service";
const ENDED_ONLY_BY_THE_PERSON: &str = "a service is ended by force only as the person restarts it, and once for each time";
const OUTDATED_FOR_GOOD: &str = "Outdated only after a hello of the build installed since, and for good";

/// The connection and its world, explored from every world at Connecting.
struct Link {
    /// "Now", for every state: far from the clock's start, so a time in the past stays an `Instant`.
    now: Instant,
}

impl Link {
    fn new() -> Self {
        Link { now: Instant::now() + Duration::from_secs(3600) }
    }

    /// Every world the connection may start in.
    fn worlds() -> Vec<Option<Service>> {
        let mut worlds = vec![
            None,
            Some(Service::new(Build::Ours, Phase::Up)),
            Some(Service::new(Build::Updated, Phase::Up)),
            Some(Service::new(Build::Ours, Phase::Starting)),
        ];
        worlds.extend([Build::Ours, Build::Updated, Build::Other].map(|build| Some(Service::new(build, Phase::Silent))));
        for progress in [None, Some(0)] {
            for goes in [true, false] {
                let rises = if progress.is_some() { RISES } else { 0 };
                worlds.push(Some(Service::new(Build::Ours, Phase::Stopping { progress, rises, goes })));
            }
        }
        for on_shutdown in [OnShutdown::Goes, OnShutdown::HoldsOn, OnShutdown::Deaf] {
            for on_term in [true, false] {
                for tellable in [true, false] {
                    worlds.push(Some(Service { on_shutdown, on_term, tellable, ..Service::new(Build::Other, Phase::Up) }));
                }
            }
        }
        worlds
    }

    /// What the world answers `act`, each way it may, and how it is then. `quiet`: nothing new, and it
    /// stays so till the last look of the wait.
    fn answers(&self, act: &Do, service: Option<Service>) -> Vec<(Observed, Option<Service>, bool)> {
        let gone = (Observed::Gone, None, false);
        match act {
            Do::Hello => match service {
                None => vec![gone],
                Some(s) => match s.phase {
                    Phase::Starting => vec![
                        (Observed::Going { progress: None }, service, true),
                        (Observed::Hello { build: s.build }, Some(Service { phase: Phase::Up, ..s }), false),
                        (Observed::Silent, Some(Service { phase: Phase::Silent, ..s }), false),
                        gone,
                    ],
                    Phase::Silent => vec![
                        (Observed::Silent, service, true),
                        (Observed::Hello { build: s.build }, Some(Service { phase: Phase::Up, ..s }), false),
                        gone,
                    ],
                    Phase::Up => vec![(Observed::Hello { build: s.build }, service, false)],
                    Phase::Stopping { progress, rises, goes } => {
                        let mut answers = vec![(Observed::Going { progress }, service, true)];
                        if let Some(p) = progress.filter(|_| rises > 0) {
                            let phase = Phase::Stopping { progress: Some(p + 1), rises: rises - 1, goes };
                            answers.push((Observed::Going { progress: Some(p + 1) }, Some(Service { phase, ..s }), false));
                        }
                        if goes {
                            answers.push(gone);
                        }
                        answers
                    }
                },
            },
            Do::Shutdown => {
                let Some(s) = service else { return vec![(Observed::Closed, None, false)] };
                match s.on_shutdown {
                    OnShutdown::Goes => [None, Some(0)]
                        .into_iter()
                        .map(|progress| {
                            let rises = if progress.is_some() { RISES } else { 0 };
                            let phase = Phase::Stopping { progress, rises, goes: true };
                            (Observed::Closed, Some(Service { phase, ..s }), false)
                        })
                        .collect(),
                    OnShutdown::HoldsOn => {
                        let phase = Phase::Stopping { progress: None, rises: 0, goes: false };
                        vec![(Observed::Closed, Some(Service { phase, ..s }), false)]
                    }
                    OnShutdown::Deaf => vec![(Observed::Closed, service, false)],
                }
            }
            // Said hello to first: ours or the build installed since answers so, untold.
            Do::Signal { force: false } => match service {
                None => vec![gone],
                Some(Service { phase: Phase::Starting, .. }) => vec![(Observed::Going { progress: None }, service, false)],
                Some(s @ Service { phase: Phase::Up, build: Build::Ours | Build::Updated, .. }) => {
                    vec![(Observed::Hello { build: s.build }, service, false)]
                }
                Some(s) if !s.tellable => vec![(Observed::Failed(Cant::Tell(TellRefusal::UnsupportedHere)), service, false)],
                Some(s) => {
                    let phase = if s.on_term { Phase::Stopping { progress: None, rises: 0, goes: true } } else { s.phase };
                    vec![(Observed::Signalled, Some(Service { phase, told: true, ..s }), false)]
                }
            },
            // Said hello to first, as when it's told to quit.
            Do::Signal { force: true } => match service {
                None => vec![gone],
                Some(s @ Service { phase: Phase::Up, build: Build::Ours | Build::Updated, .. }) => {
                    vec![(Observed::Hello { build: s.build }, service, false)]
                }
                Some(s) => {
                    let mut answers = vec![
                        (Observed::Signalled, None, false),
                        (Observed::Signalled, service, false),
                        (Observed::Failed(Cant::Tell(TellRefusal::UnsupportedHere)), service, false),
                        (Observed::Going { progress: None }, service, false),
                    ];
                    if s.phase == Phase::Silent {
                        answers.push((Observed::Hello { build: s.build }, Some(Service { phase: Phase::Up, ..s }), false));
                    }
                    answers
                }
            },
            Do::Spawn => {
                let mut answers = vec![
                    (Observed::Failed(Cant::DataDir(OsError { kind: std::io::ErrorKind::Other, code: None })), service, false),
                    (Observed::Spawned, service, false),
                ];
                if service.is_none() {
                    for build in [Build::Ours, Build::Updated, Build::Other] {
                        answers.push((Observed::Spawned, Some(Service::new(build, Phase::Starting)), false));
                    }
                }
                answers
            }
            Do::Wait(_) => unreachable!("a wait is the clock's, not the world's"),
        }
    }

    /// What may happen to the service while connected: it crashes, goes, or starts stopping on its own.
    fn troubles(service: Option<Service>) -> Vec<(Observed, Option<Service>)> {
        let mut troubles = vec![(Observed::Closed, None), (Observed::Gone, None)];
        if let Some(s) = service {
            for progress in [None, Some(0)] {
                for goes in [true, false] {
                    let rises = if progress.is_some() { RISES } else { 0 };
                    let phase = Phase::Stopping { progress, rises, goes };
                    troubles.push((Observed::Going { progress }, Some(Service { phase, ..s })));
                }
            }
        }
        troubles
    }

    /// `state` decided on `what` at `at`.
    fn hear(state: &State, what: Observed, at: Instant) -> State {
        decide(state, &Event::Observed { what, at }).expect("observations are never refused")
    }

    /// The world stays quiet: looks answered by `what`, from `at`, until the last look before the
    /// wait's deadline. Each look is the real `next` and `decide`.
    fn quiet(mut state: State, what: &Observed, mut at: Instant) -> (State, Instant) {
        // A wait whose deadline keeps moving would loop here for ever: cut it at more looks than any
        // wait has, so the time it took breaks "settles within".
        for _ in 0..2 * SETTLES_WITHIN.as_millis() / TICK.as_millis() {
            let Some(deadline) = deadline(&state) else { return (state, at) };
            match next(&state, at) {
                Some(Do::Wait(look)) if look + TICK < deadline => {
                    state = Self::hear(&state, Observed::Tick, look);
                    at = look;
                }
                Some(Do::Hello) if deadline > at + TICK => state = Self::hear(&state, what.clone(), at),
                _ => return (state, at),
            }
        }
        (state, at)
    }

    /// `state` with every time moved back by `by`, a time past cut to the one that acts alike.
    fn shift(&self, state: State, by: Duration) -> State {
        let now = self.now;
        let back = |t: Instant, floor: Instant| t.checked_sub(by).map_or(floor, |t| t.max(floor));
        let step = |step: Step| match step {
            Step::Act => Step::Act,
            Step::LookAt(at) => Step::LookAt(back(at, now)),
        };
        match state {
            State::Replacing { deadline, step: s, asked, progress } => {
                State::Replacing { deadline: back(deadline, now), step: step(s), asked, progress }
            }
            State::Terminating { deadline, step: s } => State::Terminating { deadline: back(deadline, now), step: step(s) },
            State::Silent { look_at, cant_end } => State::Silent { look_at: back(look_at, now), cant_end },
            State::Ending { deadline, step: s, asked } => State::Ending { deadline: back(deadline, now), step: step(s), asked },
            State::Spawning { deadline, step: s } => State::Spawning { deadline: back(deadline, now), step: step(s) },
            State::Connected { since } => State::Connected { since: back(since, now - STABLE_AFTER) },
            State::Lost { why, retry_at } => State::Lost { why, retry_at: back(retry_at, now) },
            State::Connecting | State::Stuck { .. } | State::Outdated => state,
        }
    }
}

/// The deadline of a wait.
fn deadline(state: &State) -> Option<Instant> {
    match state {
        State::Replacing { deadline, .. }
        | State::Terminating { deadline, .. }
        | State::Ending { deadline, .. }
        | State::Spawning { deadline, .. } => Some(*deadline),
        State::Connecting | State::Stuck { .. } | State::Silent { .. } | State::Connected { .. } | State::Lost { .. } | State::Outdated => {
            None
        }
    }
}

/// Connected, lost, stuck, silent or outdated: where the connection stops on its way.
fn settled(state: &State) -> bool {
    matches!(state, State::Connected { .. } | State::Lost { .. } | State::Stuck { .. } | State::Silent { .. } | State::Outdated)
}

fn asking(state: &State) -> bool {
    matches!(state, State::Replacing { asked: true, .. })
}

impl Model for Link {
    type State = Run;
    type Action = Action;

    fn init_states(&self) -> Vec<Run> {
        Self::worlds()
            .into_iter()
            .map(|service| Run {
                link: State::Connecting,
                service,
                unsettled: Duration::ZERO,
                at_once: 0,
                spawns: 0,
                spawned: None,
                broke: None,
            })
            .collect()
    }

    fn actions(&self, run: &Run, actions: &mut Vec<Action>) {
        if run.broke.is_some() || run.unsettled > SETTLES_WITHIN || run.at_once > STEPS_AT_ONCE {
            return;
        }
        if matches!(run.link, State::Stuck { .. } | State::Silent { .. }) {
            actions.extend([Action::Retry, Action::Restart]);
        }
        match next(&run.link, self.now) {
            Some(Do::Wait(at)) => actions.push(Action::Wait(at)),
            Some(act) => {
                for (what, service, quiet) in self.answers(&act, run.service) {
                    actions.push(Action::Answer { what, service, quiet });
                }
            }
            None if matches!(run.link, State::Connected { .. }) => {
                for (what, service) in Self::troubles(run.service) {
                    for late in [false, true] {
                        actions.push(Action::Trouble { what: what.clone(), service, late });
                    }
                }
            }
            None => {}
        }
    }

    fn next_state(&self, run: &Run, action: Action) -> Option<Run> {
        let now = self.now;
        let mut broke = None;
        let mut service = run.service;
        let mut spawns = run.spawns;
        let mut spawned = run.spawned;
        let act = next(&run.link, now);
        let heard: Option<Observed>;
        let (link, at) = match action {
            Action::Retry => {
                heard = None;
                // The person tries again: the service may be asked anew.
                service = service.map(|s| Service { asked: 0, told: false, ..s });
                (decide(&run.link, &Event::Command(Command::Retry)).expect("a retry is never refused"), now)
            }
            Action::Restart => {
                heard = None;
                (decide(&run.link, &Event::Command(Command::Restart { at: now })).expect("a restart is never refused"), now)
            }
            Action::Wait(at) => {
                heard = Some(Observed::Tick);
                (Self::hear(&run.link, Observed::Tick, at), at)
            }
            Action::Trouble { what, service: after, late } => {
                let State::Connected { since } = run.link else { unreachable!("trouble comes only while connected") };
                let at = if late { now.max(since + STABLE_AFTER) } else { now };
                service = after;
                heard = Some(what.clone());
                (Self::hear(&run.link, what, at), at)
            }
            Action::Answer { what, service: after, quiet } => {
                match act {
                    Some(Do::Shutdown) if !matches!(run.service, Some(Service { build: Build::Other, phase: Phase::Up, .. })) => {
                        broke = broke.or(Some(SHUTDOWN_AFTER_HELLO));
                    }
                    Some(Do::Signal { force: false }) if what == Observed::Signalled && run.service.is_some_and(|s| s.asked == 0) => {
                        broke = broke.or(Some(TOLD_ONLY_IF_ASKED));
                    }
                    Some(Do::Spawn) => {
                        if run.service.is_some() {
                            broke = broke.or(Some(ONE_SERVICE));
                        }
                        if spawned.is_some() {
                            broke = broke.or(Some(SPAWNS_APART));
                        }
                        spawns += 1;
                        if spawns > 1 {
                            broke = broke.or(Some(ONE_SPAWN_PER_WAY));
                        }
                        spawned = Some(now);
                    }
                    _ => {}
                }
                service = after;
                heard = Some(what.clone());
                let link = Self::hear(&run.link, what.clone(), now);
                if quiet { Self::quiet(link, &what, now) } else { (link, now) }
            }
        };
        if asking(&link)
            && !asking(&run.link)
            && let Some(s) = service.as_mut()
        {
            s.asked += 1;
            if s.asked > 1 {
                broke = broke.or(Some(ASKED_ONCE));
            }
        }
        if matches!(run.link, State::Stuck { .. }) && !matches!(link, State::Stuck { .. }) && heard.is_some() {
            broke = broke.or(Some(STUCK_ONLY_BY_THE_PERSON));
        }
        let acts = |state: &State| matches!(state, State::Ending { step: Step::Act, .. });
        if acts(&link) && heard.is_some() {
            broke = broke.or(Some(ENDED_ONLY_BY_THE_PERSON));
        }
        // Going as it's to be ended, it's looked at anew: the person's press lets it be asked again.
        if acts(&run.link) && link == State::Connecting {
            service = service.map(|s| Service { asked: 0, told: false, ..s });
        }
        let entered = link == State::Outdated && run.link != State::Outdated;
        let left = run.link == State::Outdated && link != State::Outdated;
        if left || entered && !matches!(heard, Some(Observed::Hello { build: Build::Updated })) {
            broke = broke.or(Some(OUTDATED_FOR_GOOD));
        }

        let by = at.saturating_duration_since(now);
        // The wait that ends a settled state (Lost's) is settled time: the way starts as it ends.
        let unsettled = if settled(&link) || settled(&run.link) { Duration::ZERO } else { (run.unsettled + by).min(SETTLES_WITHIN + TICK) };
        if settled(&link) {
            spawns = 0;
        }
        // What the person presses is no step of the connection's own.
        let at_once = if by.is_zero() && heard.is_some() { run.at_once.saturating_add(1) } else { 0 };
        let spawned = spawned.and_then(|t| t.checked_sub(by)).filter(|t| *t + RETRY_AFTER > now);
        Some(Run { link: self.shift(link, by), service, unsettled, at_once, spawns, spawned, broke: broke.or(run.broke) })
    }

    fn properties(&self) -> Vec<Property<Self>> {
        vec![
            Property::always(ASKED_ONCE, |_, r: &Run| r.broke != Some(ASKED_ONCE)),
            Property::always(TOLD_ONLY_IF_ASKED, |_, r: &Run| r.broke != Some(TOLD_ONLY_IF_ASKED)),
            Property::always(SHUTDOWN_AFTER_HELLO, |_, r: &Run| r.broke != Some(SHUTDOWN_AFTER_HELLO)),
            Property::always(ONE_SERVICE, |_, r: &Run| r.broke != Some(ONE_SERVICE)),
            Property::always(SPAWNS_APART, |_, r: &Run| r.broke != Some(SPAWNS_APART)),
            Property::always(ONE_SPAWN_PER_WAY, |_, r: &Run| r.broke != Some(ONE_SPAWN_PER_WAY)),
            Property::always(STUCK_ONLY_BY_THE_PERSON, |_, r: &Run| r.broke != Some(STUCK_ONLY_BY_THE_PERSON)),
            Property::always(ENDED_ONLY_BY_THE_PERSON, |_, r: &Run| r.broke != Some(ENDED_ONLY_BY_THE_PERSON)),
            Property::always(OUTDATED_FOR_GOOD, |_, r: &Run| r.broke != Some(OUTDATED_FOR_GOOD)),
            Property::always("on its way, it settles within SETTLES_WITHIN", |_, r: &Run| r.unsettled <= SETTLES_WITHIN),
            Property::always("the clock moves within STEPS_AT_ONCE steps", |_, r: &Run| r.at_once <= STEPS_AT_ONCE),
            Property::always("connected only to a service of our build", |_, r: &Run| {
                !matches!(r.link, State::Connected { .. })
                    || matches!(r.service, Some(Service { build: Build::Ours, phase: Phase::Up, .. }))
            }),
            Property::always("stuck only once a service was asked, then told or found it can't be told or ended", |_, r: &Run| {
                match &r.link {
                    State::Stuck { refused, cant_end } => {
                        r.service.is_some_and(|s| s.asked > 0 && (s.told || refused.is_some() || cant_end.is_some()))
                    }
                    _ => true,
                }
            }),
            Property::always("a service asked to stop that won't go is never left to Lost (#598)", |_, r: &Run| {
                !matches!(r.link, State::Lost { why: Lost::OldDidNotStop, .. }) || r.service.is_none_or(|s| s.asked == 0)
            }),
            Property::always("lost, it tries again by itself within RETRY_AFTER", |m: &Link, r: &Run| match &r.link {
                State::Lost { retry_at, .. } => next(&r.link, m.now) == Some(Do::Wait(*retry_at)) && *retry_at <= m.now + RETRY_AFTER,
                _ => true,
            }),
            Property::always("silent, it looks again by itself within SILENT_LOOK", |m: &Link, r: &Run| match &r.link {
                State::Silent { look_at, .. } => *look_at <= m.now + SILENT_LOOK && next(&r.link, m.now).is_some(),
                _ => true,
            }),
            Property::always("a request is held on the way, run connected, refused otherwise, and changes nothing", |_, r: &Run| {
                let decided = decide(&r.link, &Event::Command(Command::Request));
                match &r.link {
                    State::Connecting
                    | State::Replacing { .. }
                    | State::Terminating { .. }
                    | State::Ending { .. }
                    | State::Spawning { .. } => route(&r.link) == Route::Hold && decided == Ok(r.link.clone()),
                    State::Connected { .. } => route(&r.link) == Route::Run && decided == Ok(r.link.clone()),
                    State::Lost { why, .. } => decided == Err(why.clone()),
                    State::Stuck { .. } => decided == Err(Lost::StillRunning),
                    State::Silent { .. } => decided == Err(Lost::NotAnswering),
                    State::Outdated => decided == Err(Lost::Outdated),
                }
            }),
            Property::always("Try again and Restart service change nothing but Stuck and Silent", |m: &Link, r: &Run| {
                matches!(r.link, State::Stuck { .. } | State::Silent { .. })
                    || [Command::Retry, Command::Restart { at: m.now }]
                        .into_iter()
                        .all(|command| decide(&r.link, &Event::Command(command)) == Ok(r.link.clone()))
            }),
            Property::sometimes("connected", |_, r: &Run| matches!(r.link, State::Connected { .. })),
            Property::sometimes("stuck, told", |_, r: &Run| matches!(r.link, State::Stuck { refused: None, cant_end: None })),
            Property::sometimes("stuck, can't be told", |_, r: &Run| matches!(r.link, State::Stuck { refused: Some(_), cant_end: None })),
            Property::sometimes("stuck, can't be ended", |_, r: &Run| matches!(r.link, State::Stuck { cant_end: Some(_), .. })),
            Property::sometimes("silent", |_, r: &Run| matches!(r.link, State::Silent { cant_end: None, .. })),
            Property::sometimes("silent, can't be ended", |_, r: &Run| matches!(r.link, State::Silent { cant_end: Some(_), .. })),
            Property::sometimes("ended, looked at", |_, r: &Run| matches!(r.link, State::Ending { step: Step::LookAt(_), .. })),
            Property::sometimes("outdated", |_, r: &Run| r.link == State::Outdated),
            Property::sometimes("terminating", |_, r: &Run| matches!(r.link, State::Terminating { .. })),
            Property::sometimes(
                "a stop's progress rises",
                |_, r: &Run| matches!(r.link, State::Replacing { asked: true, progress: Some(p), .. } if p > 0),
            ),
            Property::sometimes("lost: old did not stop", |_, r: &Run| matches!(r.link, State::Lost { why: Lost::OldDidNotStop, .. })),
            Property::sometimes("lost: did not start", |_, r: &Run| matches!(r.link, State::Lost { why: Lost::DidNotStart, .. })),
            Property::sometimes("lost: stopped early", |_, r: &Run| matches!(r.link, State::Lost { why: Lost::StoppedEarly, .. })),
            Property::sometimes("lost: taken", |_, r: &Run| matches!(r.link, State::Lost { why: Lost::Taken, .. })),
            Property::sometimes("lost: failed", |_, r: &Run| matches!(r.link, State::Lost { why: Lost::Failed(_), .. })),
        ]
    }
}

/// Every state the connection reaches in every world has every property, and every outcome is
/// reached.
#[test]
fn the_connection_explored_in_every_world_keeps_its_properties() {
    let checker = Link::new().checker().threads(std::thread::available_parallelism().map_or(1, |n| n.get())).spawn_bfs().join();
    eprintln!("{} states, {} unique", checker.state_count(), checker.unique_state_count());
    checker.assert_properties();
}
