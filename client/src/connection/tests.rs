//! The connection against a fake world on a virtual clock: whatever holds the data dir (nothing, our
//! build, another build, one starting or stopping, each taking its time), how a service started
//! does, and what happens to it while connected (properties from #113); and the requests that
//! come in between: held, run or refused as the machine says (#121).

use machine::every;
use machine::{DecideRow, Every, Row, decide_table, sequences, table};
use proptest::prelude::*;

use super::*;

/// A service in the fake world.
#[derive(Debug, Clone)]
struct Service {
    /// Which one it is, so the connection can be held to asking each to stop at most once.
    id: usize,
    build: Is,
    /// Holds the data dir from then on; before it's a process that hasn't taken the lock yet.
    locks_at: Instant,
    /// Answers hello from then on; before it's still starting.
    up_at: Instant,
    /// Asked to stop, or stopping on its own: gone then.
    gone_at: Option<Instant>,
    /// Asked to stop, then: it refuses hellos from then on.
    asked_at: Option<Instant>,
    /// How long its stop goes on, saying how far it has got at each hello (#625), from when it's
    /// asked or else from when it holds the data dir; `None`: it never says (a build before #625).
    reports: Option<Duration>,
    /// How long it takes to stop once asked; `None`: it never does (it refuses hellos, as one
    /// stopping does, but holds on).
    stops_in: Option<Duration>,
    /// How long it takes to quit once told to (SIGTERM); `None`: it never does.
    terms_in: Option<Duration>,
    /// Says nothing until then, and hears nothing (#1915); `None`: it answers as it does.
    silent_until: Option<Instant>,
}

impl Service {
    /// How far its stop has got, as a hello at `now` says: rising until it has gone on for
    /// `reports`, then still.
    fn progress(&self, now: Instant) -> Option<u64> {
        let since = self.asked_at.unwrap_or(self.locks_at);
        let goes_on = self.reports?;
        Some(u64::try_from(now.min(since + goes_on).saturating_duration_since(since).as_millis()).unwrap())
    }
}

/// Which build a service is: ours, the one installed before ours, or one installed after we
/// hashed ours (Phantom updated while the client ran).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Is {
    Ours,
    Older,
    Newer,
}

impl Is {
    /// As the connection's hello tells it.
    fn seen(self) -> Build {
        match self {
            Is::Ours => Build::Ours,
            Is::Older => Build::Other,
            Is::Newer => Build::Updated,
        }
    }
}

/// What a service the connection starts does.
#[derive(Debug, Clone)]
enum Start {
    /// It can't be run.
    Fails,
    /// It runs, but exits before taking the lock.
    Exits,
    /// It takes the lock `locks_in`, then answers `up_in` after: as our build, a newer one, or (an
    /// older one: someone else's service took the data dir first) another.
    Starts { build: Is, locks_in: Duration, up_in: Duration },
}

/// Something that happens to the service while the connection is connected, `after` the last.
#[derive(Debug, Clone)]
enum Trouble {
    Crash,
    Stop(Duration),
}

#[derive(Debug, Clone)]
struct Fake {
    now: Instant,
    service: Option<Service>,
    start: Start,
    troubles: Vec<(Duration, Trouble)>,
    /// The last observation, so `Shutdown` can tell whether it came after a hello.
    last: Option<Observed>,
    /// The services the connection asked to stop.
    asked: Vec<usize>,
    /// The services the connection told to quit.
    signalled: Vec<usize>,
    /// Services so far, for the next's id.
    services: usize,
    /// Whether the system can end a process by force.
    ends: bool,
    /// The services the connection ended by force.
    ended: Vec<usize>,
}

impl Fake {
    fn service(&mut self) -> Option<&mut Service> {
        let now = self.now;
        if self.service.as_ref().is_some_and(|s| s.gone_at.is_some_and(|gone| gone <= now)) {
            self.service = None;
        }
        self.service.as_mut()
    }

    /// The next trouble, as the connected link sees it, if any is left.
    fn trouble(&mut self) -> Option<Observed> {
        let (after, trouble) = self.troubles.pop()?;
        self.now += after;
        let now = self.now;
        let service = self.service()?;
        Some(match trouble {
            Trouble::Crash => {
                self.service = None;
                Observed::Closed
            }
            Trouble::Stop(takes) => {
                service.gone_at = Some(now + takes);
                Observed::Going { progress: service.progress(now) }
            }
        })
    }

    /// Whether the services in this world do what's asked in time.
    fn works(&self) -> bool {
        let margin = 2 * TICK;
        // Gone within the deadline from when the connection first sees it: once up and asked to stop, or
        // else once told to quit, at that deadline.
        let gone = |s: &Service| s.gone_at.or(s.stops_in.map(|d| s.up_at.max(self.now) + d));
        let asked = |s: &Service| gone(s).is_some_and(|gone| gone + margin < self.now + REPLACE_WITHIN);
        let told = |s: &Service| s.terms_in.is_some_and(|d| d + margin < TERMINATE_WITHIN);
        // Only one of another build is told to quit: one seen stopping (ours too) only waited for.
        let stops = |s: &Service| match s.build {
            _ if s.silent_until.is_some() => false,
            Is::Ours => s.gone_at.is_none() || asked(s),
            Is::Older => asked(s) || s.gone_at.is_none() && told(s),
            Is::Newer => false,
        };
        let starts = matches!(self.start, Start::Starts { build: Is::Ours, locks_in, up_in } if locks_in + up_in + margin < START_WITHIN);
        starts
            && self.service.as_ref().is_none_or(stops)
            // Each lasts long enough to be a service stopping, not one crashing as it starts.
            && self.troubles.iter().all(|(after, t)| *after >= STABLE_AFTER && !matches!(t, Trouble::Stop(d) if *d + margin >= REPLACE_WITHIN))
    }
}

impl World for Fake {
    fn now(&self) -> Instant {
        self.now
    }

    fn run(&mut self, act: &Do) -> Observed {
        let now = self.now;
        let what = match act {
            Do::Hello => match self.service() {
                Some(s) if now < s.locks_at => Observed::Gone,
                None => Observed::Gone,
                Some(s) if s.silent_until.is_some_and(|until| now < until) => Observed::Silent,
                Some(s) if s.gone_at.is_some() || s.asked_at.is_some() => Observed::Going { progress: s.progress(now) },
                Some(s) if now < s.up_at => Observed::Going { progress: None },
                Some(s) => Observed::Hello { build: s.build.seen() },
            },
            Do::Shutdown => {
                assert_eq!(self.last, Some(Observed::Hello { build: Build::Other }), "Shutdown only after a hello from another build");
                if let Some(s) = self.service() {
                    let id = s.id;
                    s.asked_at.get_or_insert(now);
                    if let Some(d) = s.stops_in {
                        s.gone_at.get_or_insert(now + d);
                    }
                    assert!(!self.asked.contains(&id), "asks each service to stop at most once");
                    self.asked.push(id);
                }
                Observed::Closed
            }
            // The process on the socket, said hello to first: one of ours, or of the build
            // installed since, is answered as such, untold.
            Do::Signal { force: false } => match self.service() {
                Some(s) if s.silent_until.is_some_and(|until| now < until) => {
                    let id = s.id;
                    self.signalled.push(id);
                    Observed::Signalled
                }
                Some(s) if now >= s.up_at && s.gone_at.is_none() && s.asked_at.is_none() && s.build != Is::Older => {
                    Observed::Hello { build: s.build.seen() }
                }
                Some(s) if now >= s.up_at => {
                    let id = s.id;
                    if let Some(d) = s.terms_in {
                        s.gone_at = Some(s.gone_at.map_or(now + d, |gone| gone.min(now + d)));
                    }
                    assert!(!self.signalled.contains(&id), "tells each service to quit at most once");
                    self.signalled.push(id);
                    Observed::Signalled
                }
                // Nothing on the socket to tell: as a hello finds it.
                Some(s) if now < s.locks_at => Observed::Gone,
                None => Observed::Gone,
                Some(_) => Observed::Going { progress: None },
            },
            Do::Signal { force: true } => match self.service() {
                Some(s) if s.silent_until.is_none_or(|until| now >= until) && now >= s.up_at && s.build != Is::Older => {
                    Observed::Hello { build: s.build.seen() }
                }
                Some(s) => {
                    let id = s.id;
                    self.ended.push(id);
                    if self.ends {
                        self.service = None;
                    }
                    Observed::Signalled
                }
                None => Observed::Gone,
            },
            Do::Spawn => match self.start {
                Start::Fails => Observed::Failed(cant()),
                Start::Exits => Observed::Spawned,
                Start::Starts { build, locks_in, up_in } => {
                    // One already holding the data dir makes it exit.
                    if self.service().is_none() {
                        let locks_at = now + locks_in;
                        let up_at = locks_at + up_in;
                        self.services += 1;
                        let id = self.services;
                        let (stops_in, terms_in) = (Some(Duration::ZERO), Some(Duration::ZERO));
                        let (asked_at, reports) = (None, None);
                        self.service = Some(Service {
                            id,
                            build,
                            locks_at,
                            up_at,
                            gone_at: None,
                            asked_at,
                            stops_in,
                            terms_in,
                            reports,
                            silent_until: None,
                        });
                    }
                    Observed::Spawned
                }
            },
            Do::Wait(until) => {
                self.now = self.now.max(*until);
                Observed::Tick
            }
        };
        self.last = Some(what.clone());
        what
    }
}

fn secs(max: u64) -> impl Strategy<Value = Duration> {
    (0..max * 1000).prop_map(Duration::from_millis)
}

/// Up to `max` seconds, but half the time under one: a start or a crash that comes at once.
fn soon_or_secs(max: u64) -> impl Strategy<Value = Duration> {
    prop_oneof![secs(1), secs(max)]
}

fn fake() -> impl Strategy<Value = Fake> {
    let now = Instant::now();
    let service = prop_oneof![
        Just(None),
        (
            prop_oneof![Just(Is::Ours), Just(Is::Older), Just(Is::Newer)],
            secs(UP_IN.as_secs()),
            prop::option::of(secs(40)),
            prop::option::weighted(0.8, secs(40)),
            prop::option::of(secs(15)),
            prop::option::of(secs(GOES_ON.as_secs())),
            prop::option::weighted(0.2, secs(60)),
        )
            .prop_map(move |(build, up_in, gone_in, stops_in, terms_in, reports, silent)| Some(Service {
                id: 0,
                build,
                locks_at: now,
                up_at: now + up_in,
                gone_at: gone_in.map(|d| now + d),
                asked_at: None,
                stops_in,
                terms_in,
                reports,
                silent_until: silent.map(|d| now + d),
            })),
    ];
    let start = prop_oneof![
        1 => Just(Start::Fails),
        1 => Just(Start::Exits),
        8 => (prop_oneof![6 => Just(Is::Ours), 1 => Just(Is::Newer), 1 => Just(Is::Older)], soon_or_secs(8), soon_or_secs(8))
            .prop_map(|(build, locks_in, up_in)| Start::Starts { build, locks_in, up_in }),
    ];
    let trouble = (soon_or_secs(60), prop_oneof![Just(Trouble::Crash), secs(40).prop_map(Trouble::Stop)]);
    (service, start, prop::collection::vec(trouble, 0..3)).prop_map(move |(service, start, troubles)| Fake {
        now,
        service,
        start,
        troubles,
        last: None,
        asked: Vec::new(),
        signalled: Vec::new(),
        services: 0,
        ends: true,
        ended: Vec::new(),
    })
}

/// The longest a fake service's stop goes on, saying so.
const GOES_ON: Duration = Duration::from_secs(45);

/// The longest a fake service there at first takes to answer.
const UP_IN: Duration = Duration::from_secs(15);

/// Enough turns to replace a service (which answers as late, and whose stop goes on for as long,
/// as a fake's can: the deadline counts from the stop's last progress, not from the first look)
/// and start one, each to its deadline, looking every tick.
const TURNS: usize = (2
    * (UP_IN.as_millis()
        + GOES_ON.as_millis()
        + REPLACE_WITHIN.as_millis()
        + TERMINATE_WITHIN.as_millis()
        + START_WITHIN.as_millis()
        + RETRY_AFTER.as_millis())
    / TICK.as_millis()) as usize
    + 10;

/// One turn: the state before, what was done at `at` (`None`: trouble while connected), what
/// came of it, and the state after.
#[derive(Debug)]
struct Turn {
    before: State,
    at: Instant,
    act: Option<Do>,
    what: Observed,
    after: State,
    /// The service in the world after it, if any.
    service: Option<usize>,
}

/// The connection in `world` from Connecting, until it's connected with no trouble left, outdated, or
/// has taken `turns`.
fn run(world: &mut Fake, turns: usize) -> Vec<Turn> {
    let mut state = State::Connecting;
    let mut trace = Vec::new();
    for _ in 0..turns {
        let at = world.now();
        let act = next(&state, at);
        let what = match &act {
            Some(act) => world.run(act),
            None if matches!(state, State::Connected { .. }) => match world.trouble() {
                Some(what) => what,
                None => break,
            },
            None => break,
        };
        let after = decide(&state, &Event::Observed { what: what.clone(), at: world.now() }).unwrap();
        let service = world.service().map(|s| s.id);
        trace.push(Turn { before: state, at, act, what, after: after.clone(), service });
        state = after;
    }
    trace
}

fn connected(state: &State) -> bool {
    matches!(state, State::Connected { .. })
}

/// Where a connection settles: connected, lost, stuck, silent or outdated, after the turns in between.
fn settles(state: &State) -> bool {
    matches!(state, State::Connected { .. } | State::Lost { .. } | State::Stuck { .. } | State::Silent { .. } | State::Outdated)
}

proptest! {
    /// What a hello decides: connected only after our build's; outdated only after, and always
    /// after, the build installed since; lost at once when a start of ours is answered by another
    /// build. The fake asserts the rest: `Shutdown` only after a hello from another build, and at
    /// most once per service.
    #[test]
    fn a_hello_decides_by_its_build(mut world in fake()) {
        for Turn { before, what, after, .. } in run(&mut world, 4 * TURNS) {
            if connected(&after) && !connected(&before) {
                prop_assert_eq!(&what, &Observed::Hello { build: Build::Ours });
            }
            if !matches!(before, State::Lost { .. } | State::Stuck { .. } | State::Outdated | State::Connected { .. }) {
                prop_assert_eq!(after == State::Outdated, what == Observed::Hello { build: Build::Updated });
            }
            if matches!(before, State::Spawning { .. }) && what == (Observed::Hello { build: Build::Other }) {
                prop_assert!(matches!(after, State::Lost { why: Lost::Taken, .. }), "{:?}", after);
            }
        }
    }

    /// At most one service started on each way to Connected, Lost, Stuck or Outdated.
    #[test]
    fn at_most_one_spawn_per_way_to_connected(mut world in fake()) {
        let mut spawns = 0;
        for Turn { before, act, after, .. } in run(&mut world, 4 * TURNS) {
            spawns += usize::from(act == Some(Do::Spawn));
            prop_assert!(spawns <= 1, "a second spawn in {:?}", before);
            if settles(&after) && !settles(&before) {
                spawns = 0;
            }
        }
    }

    /// Services are started at least `RETRY_AFTER` apart, however soon each goes: no tight
    /// restart loop.
    #[test]
    fn spawns_are_retry_after_apart(mut world in fake()) {
        let spawns: Vec<_> = run(&mut world, 10 * TURNS).into_iter().filter(|t| t.act == Some(Do::Spawn)).map(|t| t.at).collect();
        for pair in spawns.windows(2) {
            prop_assert!(pair[1] - pair[0] >= RETRY_AFTER, "spawned {:?} apart", pair[1] - pair[0]);
        }
    }

    /// Wherever it is, a connection is connected, lost or outdated within `TURNS`.
    #[test]
    fn it_settles_within_the_turns(mut world in fake()) {
        let mut since = 0;
        for Turn { after, .. } in run(&mut world, 4 * TURNS) {
            since = if settles(&after) { 0 } else { since + 1 };
            prop_assert!(since <= TURNS);
        }
    }

    /// With services that stop and start in time, the connection connects within `TURNS`, at first and
    /// after each trouble (a service that stops or crashes after a while is no service: it starts
    /// a new one, and requests wait), and is never lost or outdated.
    #[test]
    fn with_a_working_service_it_connects(mut world in fake().prop_filter("works", Fake::works)) {
        let trace = run(&mut world, 10 * TURNS);
        let mut since = 0;
        for Turn { after, .. } in &trace {
            prop_assert!(!matches!(after, State::Lost { .. } | State::Stuck { .. } | State::Outdated), "{:?}", after);
            since = if connected(after) { 0 } else { since + 1 };
            prop_assert!(since <= TURNS);
        }
        prop_assert!(trace.last().is_some_and(|t| connected(&t.after)));
    }

    /// A service is asked to make way once at most between two connections: a connection never goes
    /// round Replacing, Lost and Connecting back to asking the same service again, waiting again
    /// for as long as it runs. (One only seen stopping is waited for, Lost and looked at again, as
    /// long as it takes: that's no asking.)
    #[test]
    fn a_service_is_replaced_once_at_most(mut world in fake()) {
        let mut replaced = Vec::new();
        let asking = |s: &State| matches!(s, State::Replacing { asked: true, .. });
        for Turn { before, after, service, .. } in run(&mut world, 10 * TURNS) {
            if connected(&after) {
                replaced.clear();
            }
            if asking(&after) && !asking(&before) {
                let service = service.expect("replacing a service that's there");
                prop_assert!(!replaced.contains(&service), "replacing service {} again, from {:?}", service, before);
                replaced.push(service);
            }
        }
    }

    /// A service of another build that goes neither when asked nor when told to quit: told once
    /// the asking's deadline passed, then stuck, where the connection does nothing more (no retry by
    /// itself), and never lost.
    #[test]
    fn a_service_that_wont_go_is_told_to_quit_then_stuck(mut world in fake().prop_map(older_that_stays)) {
        let start = world.now();
        let trace = run(&mut world, 10 * TURNS);
        let acts = |act: Do| trace.iter().filter(|t| t.act.as_ref() == Some(&act)).count();
        prop_assert_eq!(acts(Do::Shutdown), 1);
        prop_assert_eq!(acts(Do::Signal { force: false }), 1);
        let told = trace.iter().find(|t| t.act == Some(Do::Signal { force: false })).unwrap();
        prop_assert!(told.at >= start + REPLACE_WITHIN, "told to quit {:?} after asked", told.at - start);
        let never_lost = trace.iter().all(|t| !matches!(t.after, State::Lost { .. }));
        prop_assert!(never_lost, "lost on the way");
        prop_assert_eq!(trace.last().map(|t| &t.after), Some(&State::Stuck { refused: None, cant_end: None }));
        prop_assert_eq!(next(&State::Stuck { refused: None, cant_end: None }, world.now()), None);
        prop_assert!(trace.len() < TURNS, "stuck within the turns");
    }

    /// Only a service asked to stop, as another build, is ever told to quit: one seen stopping,
    /// ours finishing a long Delete too, is only waited for. Half the worlds have a service of
    /// another build that won't go, which is what gets one told to quit at all.
    #[test]
    fn only_a_service_asked_to_stop_is_told_to_quit(mut world in prop_oneof![fake(), fake().prop_map(older_that_stays)]) {
        let trace = run(&mut world, 10 * TURNS);
        for Turn { act, service, .. } in &trace {
            if *act == Some(Do::Signal { force: false }) && let Some(service) = service {
                prop_assert!(world.asked.contains(service), "told service {} to quit, never asked", service);
            }
        }
    }

    /// A service asked to stop whose stop goes on, saying how far it has got (#625): told to quit
    /// only once `REPLACE_WITHIN` has passed since it was asked and since its stop's last progress,
    /// never while the stop goes on (a real one that sticks exits by itself first:
    /// `proto::STOP_WITHIN`), and within a look of that. One that never says (a build before #625)
    /// is told `REPLACE_WITHIN` after it was asked.
    #[test]
    fn one_asked_is_told_to_quit_only_once_its_stop_stands_still(
        mut world in (fake(), prop::option::of(secs(GOES_ON.as_secs()))).prop_map(|(w, reports)| {
            let mut w = older_that_stays(w);
            w.service.as_mut().unwrap().reports = reports;
            w
        })
    ) {
        let reports = world.service.as_ref().unwrap().reports;
        let trace = run(&mut world, 10 * TURNS);
        let asked = trace.iter().find(|t| t.act == Some(Do::Shutdown)).expect("asked").at;
        let told = trace.iter().find(|t| t.act == Some(Do::Signal { force: false })).expect("told to quit").at;
        let still_from = asked + reports.unwrap_or_default();
        prop_assert!(told >= still_from + REPLACE_WITHIN, "told to quit {:?} after its stop stood still", told.saturating_duration_since(still_from));
        prop_assert!(told <= still_from + REPLACE_WITHIN + 2 * TICK, "told to quit {:?} after its stop stood still", told - still_from);
        prop_assert_eq!(trace.last().map(|t| &t.after), Some(&State::Stuck { refused: None, cant_end: None }));
    }

    /// Ours, stopping for longer than the deadline (a Delete's trashing that takes minutes): never
    /// told to quit nor stuck; lost while it stops, whether or not it says its stop goes on, and
    /// connected to the one started once it's gone.
    #[test]
    fn a_slow_stop_of_ours_is_waited_for(mut world in (fake(), prop::option::of(Just(3 * REPLACE_WITHIN))).prop_map(|(mut w, reports)| {
        let gone_at = Some(w.now + 3 * REPLACE_WITHIN);
        w.service = Some(Service {
            id: 0,
            build: Is::Ours,
            locks_at: w.now,
            up_at: w.now,
            gone_at,
            asked_at: None,
            stops_in: None,
            terms_in: Some(Duration::ZERO),
            reports,
            silent_until: None,
        });
        w.start = Start::Starts { build: Is::Ours, locks_in: Duration::ZERO, up_in: Duration::ZERO };
        w.troubles.clear();
        w
    })) {
        let trace = run(&mut world, 10 * TURNS);
        for Turn { act, after, .. } in &trace {
            prop_assert_ne!(act.as_ref(), Some(&Do::Signal { force: false }));
            prop_assert!(!matches!(after, State::Stuck { .. }), "stuck");
        }
        let lost = trace.iter().any(|t| matches!(t.after, State::Lost { why: Lost::OldDidNotStop, .. }));
        prop_assert!(lost, "lost while it stops");
        prop_assert!(trace.last().is_some_and(|t| connected(&t.after)));
    }

    /// Ours, silent for a while (#1915): said so, never told to quit, ended nor replaced, and connected by itself within a look
    /// of its answer.
    #[test]
    fn a_silent_service_is_left_alone_until_it_answers((mut world, silent) in (fake(), secs(600)).prop_map(|(w, silent)| (silent_for(w, silent), silent))) {
        let start = world.now();
        let trace = run(&mut world, 10 * TURNS);
        prop_assert!(trace.iter().all(|t| matches!(t.act, Some(Do::Hello | Do::Wait(_)))), "only looked at");
        let waits = trace.iter().all(|t| matches!(t.after, State::Silent { cant_end: false, .. } | State::Connected { .. }));
        prop_assert!(waits, "silent, then connected");
        prop_assert!(trace.last().is_some_and(|t| connected(&t.after)));
        prop_assert!(world.now() <= start + silent + SILENT_LOOK);
    }

    /// The person restarts a silent service: its process is ended, once, and the connection connects to the one started; where
    /// the system can't end it, it says so, and still connects once the service answers.
    #[test]
    fn a_silent_service_is_ended_by_the_person_alone(world in fake(), ends in any::<bool>()) {
        let mut world = silent_for(world, Duration::from_secs(60));
        world.ends = ends;
        let now = world.now();
        let state = turn(&State::Connecting, &mut world, &Event::Observed { what: Observed::Tick, at: now });
        prop_assert!(matches!(state, State::Silent { cant_end: false, .. }), "{:?}", state);
        let mut state = turn(&state, &mut world, &Event::Command(Command::Restart { at: now }));
        let mut said = false;
        for _ in 0..TURNS {
            said |= matches!(state, State::Silent { cant_end: true, .. });
            let Some(next) = step(&state, &mut world) else { break };
            state = next;
        }
        prop_assert!(connected(&state), "{:?}", state);
        prop_assert_eq!(&world.ended, &vec![0]);
        prop_assert_eq!(said, !ends);
        prop_assert_eq!(world.service().map(|s| s.id), Some(usize::from(ends)), "the one started, or the one that woke");
    }

    /// An older service that the system can't end: the connection says so, and connects to a new one once it goes after all.
    #[test]
    fn one_that_couldnt_be_ended_is_still_looked_at(world in fake().prop_map(older_that_stays)) {
        let mut world = world;
        world.ends = false;
        world.start = Start::Starts { build: Is::Ours, locks_in: Duration::ZERO, up_in: Duration::ZERO };
        world.troubles.clear();
        let mut state = State::Connecting;
        for _ in 0..10 * TURNS {
            let Some(next) = step(&state, &mut world) else { break };
            state = next;
        }
        prop_assert!(matches!(state, State::Stuck { cant_end: None, .. }), "{:?}", state);
        let now = world.now();
        state = decide(&state, &Event::Command(Command::Restart { at: now })).unwrap();
        for _ in 0..TURNS {
            if matches!(state, State::Stuck { cant_end: Some(_), .. }) {
                break;
            }
            state = step(&state, &mut world).expect("being ended");
        }
        prop_assert!(matches!(state, State::Stuck { cant_end: Some(_), .. }), "{:?}", state);
        let gone = world.now() + Duration::from_secs(60);
        world.service.as_mut().unwrap().gone_at = Some(gone);
        for _ in 0..10 * TURNS {
            let Some(next) = step(&state, &mut world) else { break };
            state = next;
        }
        prop_assert!(connected(&state), "{:?}", state);
    }
    /// A start of the build installed since ends it outdated, for good, whatever comes after.
    #[test]
    fn a_start_of_the_updated_build_ends_outdated(mut world in fake().prop_map(|mut w| {
        w.service = None;
        w.start = Start::Starts { build: Is::Newer, locks_in: Duration::ZERO, up_in: Duration::ZERO };
        w
    })) {
        let trace = run(&mut world, 4 * TURNS);
        prop_assert_eq!(trace.last().map(|t| &t.after), Some(&State::Outdated));
    }
}

/// `w` with a service of another build that never stops, nor ends when told to quit.
fn older_that_stays(mut w: Fake) -> Fake {
    w.service = Some(Service {
        id: 0,
        build: Is::Older,
        locks_at: w.now,
        up_at: w.now,
        gone_at: None,
        asked_at: None,
        stops_in: None,
        terms_in: None,
        reports: None,
        silent_until: None,
    });
    w
}

/// `w` with a service of ours that's silent for `silent`, then answers, and starts that work.
fn silent_for(mut w: Fake, silent: Duration) -> Fake {
    w = older_that_stays(w);
    let service = w.service.as_mut().unwrap();
    (service.build, service.silent_until) = (Is::Ours, Some(w.now + silent));
    w.start = Start::Starts { build: Is::Ours, locks_in: Duration::ZERO, up_in: Duration::ZERO };
    w.troubles.clear();
    w
}

// Requests (#121).

fn base() -> Instant {
    static BASE: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *BASE.get_or_init(Instant::now)
}

fn losses() -> Vec<Lost> {
    vec![
        Lost::OldDidNotStop,
        Lost::StillRunning,
        Lost::NotAnswering,
        Lost::DidNotStart,
        Lost::StoppedEarly,
        Lost::Taken,
        Lost::Outdated,
        Lost::Failed(cant()),
    ]
}

every!(State {
    State::Connecting => [State::Connecting],
    State::Replacing { .. } => [(Step::Act, true), (Step::LookAt(base()), true), (Step::LookAt(base()), false)]
        .into_iter()
        .flat_map(|(step, asked)| [None, Some(1)].map(|progress| State::Replacing { deadline: base(), step, asked, progress })),
    State::Terminating { .. } => [Step::Act, Step::LookAt(base())].map(|step| State::Terminating { deadline: base(), step }),
    State::Stuck { .. } => [None, Some(cant())]
        .into_iter()
        .flat_map(|refused| [None, Some(base())].map(|cant_end| State::Stuck { refused: refused.clone(), cant_end })),
    State::Silent { .. } => [false, true].map(|cant_end| State::Silent { look_at: base(), cant_end }),
    State::Ending { .. } => [Step::Act, Step::LookAt(base())]
        .into_iter()
        .flat_map(|step| [true, false].map(|asked| State::Ending { deadline: base(), step, asked })),
    State::Spawning { .. } => [Step::Act, Step::LookAt(base())].map(|step| State::Spawning { deadline: base(), step }),
    State::Connected { .. } => [State::Connected { since: base() }],
    // Due at once, or only after the ticks at `base`: a tick before it changes nothing.
    State::Lost { .. } => [base(), base() + STABLE_AFTER]
        .into_iter()
        .flat_map(|retry_at| losses().into_iter().map(move |why| State::Lost { why, retry_at })),
    State::Outdated => [State::Outdated],
});

every!(Command { Command::Request => [Command::Request], Command::Restart { .. } => [Command::Restart { at: base() }] });

every!(Observed {
    Observed::Hello { .. } => [Build::Ours, Build::Updated, Build::Other].map(|build| Observed::Hello { build }),
    Observed::Going { .. } => [None, Some(1), Some(2)].map(|progress| Observed::Going { progress }),
    Observed::Silent => [Observed::Silent],
    Observed::Gone => [Observed::Gone],
    Observed::Closed => [Observed::Closed],
    Observed::Spawned => [Observed::Spawned],
    Observed::Signalled => [Observed::Signalled],
    Observed::Failed(_) => [Observed::Failed(cant())],
    Observed::Tick => [Observed::Tick],
});

every!(Event {
    Event::Command(_) => Command::every().into_iter().map(Event::Command),
    Event::Observed { .. } => Observed::every().into_iter().flat_map(|what| {
        [Duration::ZERO, STABLE_AFTER, RETRY_AFTER + STABLE_AFTER].map(move |d| Event::Observed { what: what.clone(), at: base() + d })
    }),
});

fn waiting(s: &State) -> bool {
    matches!(s, State::Connecting | State::Replacing { .. } | State::Terminating { .. } | State::Ending { .. } | State::Spawning { .. })
}

fn why_of(s: &State) -> Option<Lost> {
    match s {
        State::Lost { why, .. } => Some(why.clone()),
        State::Stuck { .. } => Some(Lost::StillRunning),
        State::Silent { .. } => Some(Lost::NotAnswering),
        State::Outdated => Some(Lost::Outdated),
        State::Connecting
        | State::Replacing { .. }
        | State::Terminating { .. }
        | State::Ending { .. }
        | State::Spawning { .. }
        | State::Connected { .. } => None,
    }
}

fn decide_rows() -> Vec<DecideRow<Connection>> {
    vec![
        Row {
            says: "a request in a state that's reached or being reached leaves it as it is",
            when: |s, e| matches!(e, Event::Command(Command::Request)) && why_of(s).is_none(),
            then: |s, _, out| out.as_ref() == Ok(s),
        },
        Row {
            says: "a request while lost, stuck, silent or outdated is refused with why",
            when: |s, e| matches!(e, Event::Command(Command::Request)) && why_of(s).is_some(),
            then: |s, _, out| out.as_ref() == Err(&why_of(s).unwrap()),
        },
        Row {
            says: "restarting the service while stuck or silent ends it, by a deadline from then",
            when: |s, e| matches!(e, Event::Command(Command::Restart { .. })) && matches!(s, State::Stuck { .. } | State::Silent { .. }),
            then: |s, _, out| {
                let asked = matches!(s, State::Stuck { .. });
                out.as_ref() == Ok(&State::Ending { deadline: base() + TERMINATE_WITHIN, step: Step::Act, asked })
            },
        },
        Row {
            says: "restarting anywhere else changes nothing: the connection is on its way already",
            when: |s, e| matches!(e, Event::Command(Command::Restart { .. })) && !matches!(s, State::Stuck { .. } | State::Silent { .. }),
            then: |s, _, out| out.as_ref() == Ok(s),
        },
        Row { says: "an observation is never refused", when: |_, e| matches!(e, Event::Observed { .. }), then: |_, _, out| out.is_ok() },
    ]
}

/// What a service that won't go comes to: one asked to stop (another build) is told to quit past
/// the asking's deadline, stuck past the telling's, and stuck it stays whatever is observed, never
/// lost on the way but by a failed hello, so it never tries again by itself. One only seen stopping
/// (ours too) is never told: past the deadline the connection is lost, and looks again by itself.
fn wont_go() -> Vec<DecideRow<Connection>> {
    fn tick_at(e: &Event) -> Option<Instant> {
        match e {
            Event::Observed { what: Observed::Tick, at } => Some(*at),
            Event::Command(_) | Event::Observed { .. } => None,
        }
    }
    vec![
        Row::always("a tick past the asking's deadline tells it to quit", |s, e, out| match (s, tick_at(e)) {
            (State::Replacing { deadline, asked: true, .. }, Some(at)) if at >= *deadline => {
                *out == Ok(State::Terminating { deadline: at + TERMINATE_WITHIN, step: Step::Act })
            }
            _ => true,
        }),
        Row::always("a tick past the deadline of one only seen stopping: lost, never told", |s, e, out| match (s, tick_at(e)) {
            (State::Replacing { deadline, asked: false, .. }, Some(at)) if at >= *deadline => {
                *out == Ok(State::Lost { why: Lost::OldDidNotStop, retry_at: at + RETRY_AFTER })
            }
            _ => true,
        }),
        Row::always("one asked whose stop has got further has REPLACE_WITHIN from then (#625)", |s, e, out| match (s, e) {
            (
                State::Replacing { asked: true, progress: seen, .. },
                Event::Observed { what: Observed::Going { progress: Some(now) }, at },
            ) if *seen != Some(*now) => {
                *out == Ok(State::Replacing {
                    deadline: *at + REPLACE_WITHIN,
                    step: Step::LookAt(*at + TICK),
                    asked: true,
                    progress: Some(*now),
                })
            }
            _ => true,
        }),
        Row::always("one only seen stopping keeps its deadline, however far its stop has got", |s, e, out| match (s, e) {
            (State::Replacing { deadline, asked: false, .. }, Event::Observed { what: Observed::Going { .. }, .. }) => {
                matches!(out, Ok(State::Replacing { deadline: d, .. }) if d == deadline)
            }
            _ => true,
        }),
        Row::always("only one asked is told to quit", |s, _, out| {
            !matches!(out, Ok(State::Terminating { .. })) || matches!(s, State::Replacing { asked: true, .. } | State::Terminating { .. })
        }),
        Row::always("a tick past the telling's deadline: stuck", |s, e, out| match (s, tick_at(e)) {
            (State::Terminating { deadline, .. }, Some(at)) if at >= *deadline => {
                *out == Ok(State::Stuck { refused: None, cant_end: None })
            }
            _ => true,
        }),
        Row::always("it can't be told: stuck, with why", |s, e, out| match (s, e) {
            (State::Terminating { step: Step::Act, .. }, Event::Observed { what: Observed::Failed(why), .. }) => {
                *out == Ok(State::Stuck { refused: Some(why.clone()), cant_end: None })
            }
            _ => true,
        }),
        Row::always("a hello that fails while it's looked at: lost, as anywhere else", |s, e, out| match (s, e) {
            (State::Terminating { step: Step::LookAt(_), .. }, Event::Observed { what: Observed::Failed(why), at }) => {
                *out == Ok(State::Lost { why: Lost::Failed(why.clone()), retry_at: *at + RETRY_AFTER })
            }
            _ => true,
        }),
        Row::always("told once: it's only looked at from then on, whatever comes", |s, _, out| {
            !matches!(s, State::Terminating { step: Step::LookAt(_), .. }) || !matches!(out, Ok(State::Terminating { step: Step::Act, .. }))
        }),
        Row::always("stuck, and never ended by force, stays stuck on every observation", |s, e, out| {
            !(matches!(s, State::Stuck { cant_end: None, .. }) && matches!(e, Event::Observed { .. })) || *out == Ok(s.clone())
        }),
        Row::always("one asked, and telling it to quit, are lost only by a failure", |s, e, out| {
            !matches!(s, State::Replacing { asked: true, .. } | State::Terminating { .. })
                || !matches!(out, Ok(State::Lost { .. }))
                || matches!(e, Event::Observed { what: Observed::Failed(_), .. })
        }),
    ]
}

/// A silent service (#1915): nothing is done to it but by the person, and one that couldn't be ended says so.
fn silent() -> Vec<DecideRow<Connection>> {
    fn seen(e: &Event) -> Option<(&Observed, Instant)> {
        match e {
            Event::Observed { what, at } => Some((what, *at)),
            Event::Command(_) => None,
        }
    }
    vec![
        Row::always("only the person has a service ended by force", |s, e, out| {
            !matches!(out, Ok(State::Ending { .. }))
                || matches!(s, State::Ending { .. })
                || matches!(e, Event::Command(Command::Restart { .. }))
        }),
        Row::always("one that says something before it's ended isn't: it's looked at anew", |s, e, out| match (s, seen(e)) {
            (State::Ending { step: Step::Act, .. }, Some((Observed::Hello { build: Build::Other } | Observed::Going { .. }, _))) => {
                *out == Ok(State::Connecting)
            }
            _ => true,
        }),
        Row::always("ended once: it's only looked at from then on", |s, _, out| {
            !matches!(s, State::Ending { step: Step::LookAt(_), .. }) || !matches!(out, Ok(State::Ending { step: Step::Act, .. }))
        }),
        Row::always("silent is looked at SILENT_LOOK after it was last silent, and stays as it was", |s, e, out| match (s, seen(e)) {
            (State::Silent { cant_end, .. }, Some((Observed::Silent, at))) => {
                *out == Ok(State::Silent { look_at: at + SILENT_LOOK, cant_end: *cant_end })
            }
            _ => true,
        }),
        Row::always("silent goes on as Connecting would, whatever else a hello finds", |s, e, out| match (s, seen(e)) {
            (State::Silent { .. }, Some((Observed::Hello { .. } | Observed::Going { .. } | Observed::Gone | Observed::Failed(_), _))) => {
                *out == decide(&State::Connecting, e)
            }
            _ => true,
        }),
        Row::always("one that couldn't be ended, or didn't go, is where it was, saying so", |s, e, out| {
            let at = match (s, seen(e)) {
                (State::Ending { step: Step::Act, .. }, Some((Observed::Failed(_), at))) => at,
                (State::Ending { deadline, .. }, Some((Observed::Tick, at))) if at >= *deadline => at,
                _ => return true,
            };
            let State::Ending { asked, .. } = s else { unreachable!() };
            *out == Ok(match asked {
                true => State::Stuck { refused: None, cant_end: Some(at + SILENT_LOOK) },
                false => State::Silent { look_at: at + SILENT_LOOK, cant_end: true },
            })
        }),
        Row::always("nothing else says it couldn't be ended", |s, _, out| {
            !matches!(out, Ok(State::Stuck { cant_end: Some(_), .. } | State::Silent { cant_end: true, .. }))
                || matches!(s, State::Ending { .. } | State::Stuck { cant_end: Some(_), .. } | State::Silent { cant_end: true, .. })
        }),
        Row::always("stuck after that, it goes on by itself once the old one goes or one of ours answers", |s, e, out| {
            let (State::Stuck { cant_end: Some(_), refused }, Some((what, at))) = (s, seen(e)) else { return true };
            *out == Ok(match what {
                Observed::Hello { build: Build::Ours } => State::Connected { since: at },
                Observed::Hello { build: Build::Updated } => State::Outdated,
                Observed::Gone => State::Spawning { deadline: at + START_WITHIN, step: Step::Act },
                Observed::Hello { build: Build::Other } | Observed::Going { .. } | Observed::Silent | Observed::Failed(_) => {
                    State::Stuck { refused: refused.clone(), cant_end: Some(at + SILENT_LOOK) }
                }
                Observed::Closed | Observed::Spawned | Observed::Signalled | Observed::Tick => s.clone(),
            })
        }),
    ]
}

/// When a lost connection tries again, and when a service that went is taken for one that crashed.
fn timing() -> Vec<DecideRow<Connection>> {
    vec![
        Row::always("lost tries again at a tick from its retry_at on, and not before", |s, e, out| match (s, e) {
            (State::Lost { retry_at, .. }, Event::Observed { what: Observed::Tick, at }) => {
                *out == Ok(if at >= retry_at { State::Connecting } else { s.clone() })
            }
            _ => true,
        }),
        Row::always("a service gone within STABLE_AFTER of connecting crashed: lost, and only that one", |s, e, out| match (s, e) {
            (State::Connected { since }, Event::Observed { what: Observed::Closed | Observed::Gone | Observed::Going { .. }, at }) => {
                let early = *out == Ok(State::Lost { why: Lost::StoppedEarly, retry_at: *at + RETRY_AFTER });
                early == (*at < *since + STABLE_AFTER)
            }
            _ => true,
        }),
    ]
}

/// Every row that holds whatever the state and event.
fn always() -> Vec<DecideRow<Connection>> {
    wont_go().into_iter().chain(silent()).chain(timing()).collect()
}

fn route_rows() -> Vec<Row<State, Command, Route>> {
    vec![
        Row { says: "connected: run it now", when: |s, _| matches!(s, State::Connected { .. }), then: |_, _, r| *r == Route::Run },
        Row { says: "being reached: hold it", when: |s, _| waiting(s), then: |_, _, r| *r == Route::Hold },
        Row {
            says: "lost, stuck, silent or outdated: refuse it, with why",
            when: |s, _| why_of(s).is_some(),
            then: |s, _, r| *r == Route::Refuse(why_of(s).unwrap()),
        },
    ]
}

#[test]
fn a_request_routes_by_the_state() {
    table(
        |s, _: &Command| route(s),
        &route_rows(),
        &[Row::always("agrees with decide on a request", |s, _, r| {
            decide(s, &Event::Command(Command::Request))
                == match r {
                    Route::Refuse(why) => Err(why.clone()),
                    Route::Hold | Route::Run => Ok(s.clone()),
                }
        })],
    );
}

/// Something the connection couldn't do, any: the machine only carries it.
fn cant() -> Cant {
    Cant::Spawn { exe: "phantom-service".into(), error: OsError { kind: std::io::ErrorKind::NotFound, code: None } }
}

/// A `Cant` shown as an error (the CLI, a log) says what the window says.
#[test]
fn a_cant_as_an_error_is_worded_as_shown() {
    assert_eq!(cant().to_string(), crate::display::connection::cant(&cant()).as_str());
}

/// A world that keeps every state the connection told it of.
struct Watched {
    world: Fake,
    seen: Vec<State>,
}

impl World for Watched {
    fn now(&self) -> Instant {
        self.world.now()
    }

    fn run(&mut self, act: &Do) -> Observed {
        self.world.run(act)
    }

    fn observed(&mut self, state: &State) {
        self.seen.push(state.clone());
    }
}

proptest! {
    /// Turns driven from outside, as the app's thread drives them (a wait carried out by the
    /// caller, then its Tick; a trouble while connected), take the steps the connection takes one at
    /// a time: each state decided is told to the world, in order, and a turn ends only where the
    /// connection waits or has nothing to do.
    #[test]
    fn turns_take_the_steps_of_one_at_a_time(world in fake()) {
        let one_at_a_time: Vec<State> = run(&mut world.clone(), 4 * TURNS).into_iter().map(|t| t.after).collect();
        let at = world.now();
        let mut watched = Watched { world, seen: Vec::new() };
        // The clock's reading changes nothing yet: this turn only carries out what Connecting asks.
        let mut state = turn(&State::Connecting, &mut watched, &Event::Observed { what: Observed::Tick, at });
        while watched.seen.len() <= one_at_a_time.len() {
            let waits = next(&state, watched.now());
            prop_assert!(matches!(waits, Some(Do::Wait(_)) | None), "a turn ended in {:?}", state);
            prop_assert_eq!(watched.seen.last(), Some(&state));
            let what = match waits {
                Some(act) => watched.world.run(&act),
                None if connected(&state) => match watched.world.trouble() {
                    Some(what) => what,
                    None => break,
                },
                None => break,
            };
            let at = watched.now();
            state = turn(&state, &mut watched, &Event::Observed { what, at });
        }
        prop_assert_eq!(&watched.seen[0], &State::Connecting);
        let n = (watched.seen.len() - 1).min(one_at_a_time.len());
        prop_assert_eq!(&watched.seen[1..=n], &one_at_a_time[..n]);
    }
}

#[test]
fn decide_by_the_table() {
    decide_table::<Connection>(&decide_rows(), &always());
}

#[test]
fn decide_by_generated_sequences() {
    sequences::<Connection>(State::every(), 12, &decide_rows(), &always());
}

/// A request in the driver: the number it came as.
type Job = u32;

/// A connection with requests, in a fake world: turns of the connection, and requests asked between them.
struct Driver {
    world: Fake,
    state: State,
    requests: Requests<Job>,
    asked: Job,
    ran: Vec<Job>,
    refused: Vec<(Job, Lost)>,
}

impl Driver {
    fn new(world: Fake) -> Self {
        Self { world, state: State::Connecting, requests: Requests::default(), asked: 0, ran: Vec::new(), refused: Vec::new() }
    }

    /// Does what the machine said of each request, holding it to what was promised.
    fn carry_out(&mut self, verdicts: Vec<Verdict<Job>>) -> Result<(), TestCaseError> {
        for verdict in verdicts {
            match verdict {
                Verdict::Run(job) => {
                    prop_assert!(connected(&self.state), "job {job} ran in {:?}", self.state);
                    self.ran.push(job);
                }
                Verdict::Refuse(job, why) => {
                    prop_assert_eq!(Some(why.clone()), why_of(&self.state), "job {} refused in {:?}", job, self.state);
                    self.refused.push((job, why));
                }
            }
        }
        Ok(())
    }

    fn ask(&mut self) -> Result<(), TestCaseError> {
        let job = self.asked;
        self.asked += 1;
        let verdicts = self.requests.ask(&self.state, job);
        if connected(&self.state) {
            prop_assert_eq!(&verdicts, &vec![Verdict::Run(job)], "a request while connected runs at once");
        }
        self.carry_out(verdicts)
    }

    /// One turn of the connection, then what's held settled; false when it has none to take.
    fn turn(&mut self) -> Result<bool, TestCaseError> {
        let act = next(&self.state, self.world.now());
        let what = match &act {
            Some(act) => self.world.run(act),
            None if connected(&self.state) => match self.world.trouble() {
                Some(what) => what,
                None => return Ok(false),
            },
            None => return Ok(false),
        };
        self.state = decide(&self.state, &Event::Observed { what, at: self.world.now() }).unwrap();
        let verdicts = self.requests.settle(&self.state);
        self.carry_out(verdicts)?;
        Ok(true)
    }
}

#[derive(Debug, Clone)]
enum Op {
    Ask,
    Turns(usize),
}

fn ops() -> impl Strategy<Value = Vec<Op>> {
    prop::collection::vec(prop_oneof![3 => Just(Op::Ask), 2 => (1..40usize).prop_map(Op::Turns)], 0..30)
}

proptest! {
    /// Requests interleaved with a connection's turns in any world: each is run exactly once, or refused
    /// with why; none runs while not connected (nor is refused unless lost or outdated); the held
    /// run in the order they came, after the connection connects; and none is left held once it settles.
    #[test]
    fn every_request_runs_once_or_is_refused(world in fake(), ops in ops()) {
        let mut d = Driver::new(world);
        for op in ops {
            match op {
                Op::Ask => d.ask()?,
                Op::Turns(n) => {
                    for _ in 0..n {
                        if !d.turn()? {
                            break;
                        }
                    }
                }
            }
        }
        let mut turns = 0;
        while !settles(&d.state) && turns < 2 * TURNS {
            d.turn()?;
            turns += 1;
        }
        prop_assert!(settles(&d.state), "still {:?}", d.state);
        prop_assert!(d.requests.is_empty(), "{} held in {:?}", d.requests.len(), d.state);
        let mut all: Vec<Job> = d.ran.iter().copied().chain(d.refused.iter().map(|(j, _)| *j)).collect();
        all.sort_unstable();
        prop_assert_eq!(all, (0..d.asked).collect::<Vec<_>>(), "each exactly once");
        prop_assert!(d.ran.windows(2).all(|w| w[0] < w[1]), "ran out of order: {:?}", d.ran);
    }

    /// Asked while the connection is being reached, a request waits, and once it connects runs: with a
    /// working service, none is ever refused.
    #[test]
    fn with_a_working_service_none_is_refused(world in fake().prop_filter("works", Fake::works), ops in ops()) {
        let mut d = Driver::new(world);
        for op in ops {
            match op {
                Op::Ask => d.ask()?,
                Op::Turns(n) => {
                    for _ in 0..n {
                        if !d.turn()? {
                            break;
                        }
                    }
                }
            }
        }
        while !connected(&d.state) {
            prop_assert!(d.turn()?, "stuck in {:?}", d.state);
        }
        prop_assert!(d.refused.is_empty(), "{:?}", d.refused);
        prop_assert_eq!(d.ran.len() as u32, d.asked);
    }
}
