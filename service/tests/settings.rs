//! Every setting through a real service, end to end through `client`, over generated sequences of
//! adds, pauses and resumes, setting changes, restarts of the service and clients connecting while
//! the engine restarts, against a model. After every step:
//! - what's set reads back, and a refused change (a folder that doesn't exist, a speed limit out of
//!   range) stored nothing;
//! - every torrent is still there and as wanted (running or stopped), and its progress never
//!   went down, across engine restarts (a new port or UPnP) and service restarts;
//! - exactly one librqbit session runs: the service listens for peers on one port, the one it
//!   says, which is the port set unless another program has it;
//! - a client that connects while the engine restarts is answered, never refused as stopping, and
//!   meets the same service;
//! - where the system says so (macOS lists the power assertion; Linux's logind locks need a login session
//!   a CI runner lacks), the service keeps the machine awake exactly while the setting is on and a torrent is
//!   downloading, fetching info or checking, and no longer once it's stopping, before it exits.
//!
//! Every case ends the same way: a download limit set and an upload limit refused, kept across a
//! restart; then a torrent downloading, the setting turned off and on again, and a stop. So whatever
//! was generated, each case shows a limit applied and kept, the actor hearing of the setting, and
//! releasing at a stop.

mod fake;

use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use client::setting::{self, ValueProblem};
use client::{Client, Failure};
use proptest::prelude::*;
use proto::{
    AbsolutePath, AddSource, Direction, ListenPort, Ratio, Refusal, SeedTime, SeedingLimits, Setting, Settings, SpeedLimit, SpeedLimits,
    Status, TorrentCommand, TorrentId, Unavailable,
};

/// Torrents to add, each a folder of two files; the odd ones miss a file on disk, so they download.
const PACKS: usize = 4;
const PIECE: usize = 16 * 1024;
/// Ports the steps pin, few enough that a case meets one again.
const PINNED: usize = 8;

#[derive(Debug, Clone)]
enum Step {
    Add {
        pack: usize,
        paused: bool,
    },
    /// Pause or resume the torrent added `n`th.
    Pause(usize),
    Resume(usize),
    /// One of the folders, which exist: never restarts the engine.
    Destination(Option<usize>),
    /// A folder that doesn't exist: refused.
    MissingDestination,
    /// Pin the `n`th of the case's ports, or pick automatically.
    Port(Option<usize>),
    /// Text that isn't a port, refused before it's sent.
    BadPort(String),
    Upnp(Option<bool>),
    /// Torrents added from here on start, or wait for a Resume (#1962).
    StartNewTorrents(Option<bool>),
    KeepAwake(Option<bool>),
    /// `None`: never.
    SeedRatio(Option<Ratio>),
    SeedTime(Option<SeedTime>),
    /// `None`: unlimited.
    Limit {
        direction: Direction,
        limit: Option<SpeedLimit>,
    },
    /// A new port, the `n`th or the one after it, with another client connecting again and again
    /// until it's answered.
    ConnectDuringRestart(usize),
    /// Pin a port another program has, so the service listens on a temporary one; change the
    /// folder, which mustn't restart the engine; then let the port go and the service pick it.
    FolderWhilePinnedTaken {
        folder: usize,
    },
    /// Stop the service and start a new one.
    Restart,
}

fn speed() -> impl Strategy<Value = SpeedLimit> {
    prop_oneof![Just(SpeedLimit::MIN), Just(SpeedLimit::MAX), SpeedLimit::MIN..=SpeedLimit::MAX].prop_map(|b| SpeedLimit::new(b).unwrap())
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        3 => (0..PACKS, any::<bool>()).prop_map(|(pack, paused)| Step::Add { pack, paused }),
        1 => (0..PACKS).prop_map(Step::Pause),
        1 => (0..PACKS).prop_map(Step::Resume),
        1 => proptest::option::of(0..2usize).prop_map(Step::Destination),
        1 => Just(Step::MissingDestination),
        2 => proptest::option::of(0..PINNED).prop_map(Step::Port),
        1 => prop_oneof!["[a-z]{1,5}", "[7-9][0-9]{4}", Just("0".to_owned())].prop_map(Step::BadPort),
        2 => proptest::option::of(any::<bool>()).prop_map(Step::Upnp),
        2 => proptest::option::of(any::<bool>()).prop_map(Step::StartNewTorrents),
        2 => proptest::option::of(any::<bool>()).prop_map(Step::KeepAwake),
        3 => (
            prop_oneof![Just(Direction::Download), Just(Direction::Upload)],
            proptest::option::of(speed()),
        )
            .prop_map(|(direction, limit)| Step::Limit { direction, limit }),
        1 => proptest::option::of(prop_oneof![Just(1), Just(Ratio::MAX_HUNDREDTHS), 1..=Ratio::MAX_HUNDREDTHS])
            .prop_map(|h| Step::SeedRatio(h.map(|h| Ratio::new(h).unwrap()))),
        1 => proptest::option::of(prop_oneof![Just(1), Just(SeedTime::MAX_MINUTES), 1..=SeedTime::MAX_MINUTES])
            .prop_map(|m| Step::SeedTime(m.map(|m| SeedTime::new(m).unwrap()))),
        1 => (0..PINNED).prop_map(Step::ConnectDuringRestart),
        1 => (0..2usize).prop_map(|folder| Step::FolderWhilePinnedTaken { folder }),
        1 => Just(Step::Restart),
    ]
}

/// What the settings should be, as far as the steps decide them.
#[derive(Debug, Clone, PartialEq)]
struct Stored {
    default_destination: Option<AbsolutePath>,
    listen_port: ListenPort,
    upnp: bool,
    start_new_torrents: bool,
    keep_awake: bool,
    speed_limits: SpeedLimits,
    seeding: SeedingLimits,
}

impl Stored {
    fn of(settings: &Settings) -> Self {
        Self {
            default_destination: settings.default_destination.clone(),
            listen_port: settings.listen_port,
            upnp: settings.upnp,
            start_new_torrents: settings.start_new_torrents,
            keep_awake: settings.keep_awake,
            speed_limits: settings.speed_limits,
            seeding: settings.seeding,
        }
    }
}

/// A torrent added: whether it's wanted running, and the most progress seen.
#[derive(Debug)]
struct Added {
    id: TorrentId,
    running: bool,
    progress: u64,
}

struct Case {
    root: PathBuf,
    client: Client,
    /// The pid of the service running now: `lsof` on the lock scans every process (0.1 s), so it's
    /// asked once per service, not once per check.
    pid: String,
    stored: Stored,
    /// The ports the steps pin.
    pinned: [NonZeroU16; PINNED],
    /// Ports the test listens on itself, to take them from the service: two, as the service may
    /// still listen on the one the last such step picked.
    spare: [NonZeroU16; 2],
    _ports: fake::Ports,
    /// By pack.
    added: BTreeMap<usize, Added>,
    /// In the order they were added.
    order: Vec<usize>,
    torrents: Vec<Vec<u8>>,
    /// Prints the service's log when the case is dropped.
    _log: fake::ServiceLog,
}

fn connect() -> Client {
    Client::connect_or_spawn(env!("CARGO_BIN_EXE_phantom-service").as_ref()).unwrap()
}

fn folder(root: &Path, i: usize) -> AbsolutePath {
    AbsolutePath::new(root.join(format!("folder-{i}"))).unwrap()
}

/// Two files of two pieces each in `content/pack-<i>`, and a .torrent of them whose tracker is a
/// closed local port; the odd packs then lose their second file, so they have something to get.
fn packs(root: &Path) -> Vec<Vec<u8>> {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    (0..PACKS)
        .map(|i| {
            let pack = root.join(format!("content/pack-{i}"));
            std::fs::create_dir_all(&pack).unwrap();
            for f in 0..2 {
                let bytes: Vec<u8> = (0..2 * PIECE).map(|n| (n * 7 + i * 31 + f * 13) as u8).collect();
                std::fs::write(pack.join(format!("{f}.bin")), bytes).unwrap();
            }
            let options = librqbit::CreateTorrentOptions {
                name: None,
                trackers: vec!["http://127.0.0.1:1/announce".into()],
                piece_length: Some(PIECE as u32),
            };
            let created = runtime.block_on(async {
                let spawner = librqbit::spawn_utils::BlockingSpawner::new(1);
                librqbit::create_torrent(&pack, options, &spawner).await.unwrap()
            });
            if i % 2 == 1 {
                std::fs::remove_file(pack.join("1.bin")).unwrap();
            }
            created.as_bytes().unwrap().to_vec()
        })
        .collect()
}

/// What the service logs once the system has taken back what kept the computer awake.
const LET_GO: &str = "letting the computer sleep";

/// The log of the data dir's services.
fn service_log() -> String {
    std::fs::read_to_string(proto::files::data_dir().join("service.log")).unwrap_or_default()
}

/// How many times the services of this data dir restarted their engine, from their log.
fn engine_restarts() -> usize {
    service_log().matches("restarting the engine").count()
}

/// The limits the data dir's services last ran their sessions with, from their log.
fn limits_applied() -> Option<SpeedLimits> {
    let log = service_log();
    let line = log.lines().rev().find(|l| l.contains("speed limits"))?;
    let bps = |name: &str| -> Option<SpeedLimit> {
        let value = line.split(&format!("{name}=")).nth(1)?.split_whitespace().next()?;
        SpeedLimit::new(value.parse().ok()?).ok()
    };
    Some(SpeedLimits { download: bps("download_bps"), upload: bps("upload_bps") })
}

/// The pid of the service running on the data dir.
fn service_pid() -> String {
    proto::platform::testing::server_pid(&proto::files::socket_path()).unwrap().to_string()
}

/// The TCP ports the service listens on: one librqbit session's peer listener.
#[cfg(windows)]
fn listening(pid: &str) -> Vec<u16> {
    let out = Command::new("netstat").args(["-ano"]).output().unwrap();
    let mut ports: Vec<u16> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            ["TCP", at, _, "LISTENING", owner] if owner == pid => at.rsplit(':').next()?.parse().ok(),
            _ => None,
        })
        .collect();
    ports.sort();
    ports.dedup();
    ports
}

/// The TCP ports the service listens on: one librqbit session's peer listener.
#[cfg(unix)]
fn listening(pid: &str) -> Vec<u16> {
    let out = Command::new("lsof").args(["-nP", "-a", "-p", pid, "-iTCP", "-sTCP:LISTEN", "-Fn"]).output().unwrap();
    let mut ports: Vec<u16> =
        String::from_utf8(out.stdout).unwrap().lines().filter_map(|l| l.strip_prefix('n')?.rsplit(':').next()?.parse().ok()).collect();
    ports.sort();
    ports.dedup();
    ports
}

/// Whether macOS lists the service's assertion that keeps the Mac awake.
#[cfg(target_os = "macos")]
fn keeps_awake(pid: &str) -> Option<bool> {
    let out = Command::new("pmset").args(["-g", "assertions"]).output().unwrap();
    let owner = format!("pid {pid}(");
    Some(String::from_utf8(out.stdout).unwrap().lines().any(|l| l.contains(&owner) && l.contains("PreventUserIdleSystemSleep")))
}

/// `None`: nothing here says whether the service keeps the machine awake (Linux's locks are logind's, which a
/// session-less runner has none of; Windows lists power requests by program, so another test's would count; `awake::held_exactly_while_on_and_downloading` covers the rule).
#[cfg(not(target_os = "macos"))]
fn keeps_awake(_pid: &str) -> Option<bool> {
    None
}

impl Case {
    fn new(root: &Path) -> Self {
        let log = fake::isolate(root);
        for i in 0..2 {
            std::fs::create_dir_all(folder(root, i)).unwrap();
        }
        let torrents = packs(root);
        let mut client = connect();
        let pid = service_pid();
        let stored = Stored::of(&client.settings().unwrap());
        let mut ports = fake::Ports::reserve();
        let pinned = std::array::from_fn(|_| ports.take());
        let spare = std::array::from_fn(|_| ports.take());
        let (added, order) = Default::default();
        Self { root: root.to_owned(), client, pid, stored, pinned, spare, _ports: ports, added, order, torrents, _log: log }
    }

    /// The list once no torrent is checking: what a restart's done with them.
    fn settled(&mut self) -> Vec<proto::TorrentInfo> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let list = self.client.list().unwrap();
            let busy = list.iter().any(|t| matches!(t.status, Status::Checking | Status::FetchingInfo));
            if !busy || Instant::now() > deadline {
                return list;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn check(&mut self, settings: &Settings) -> Result<(), TestCaseError> {
        prop_assert_eq!(&Stored::of(settings), &self.stored, "what's stored");
        prop_assert_eq!(limits_applied(), Some(self.stored.speed_limits), "the limits the torrents run with");
        prop_assert_eq!(settings.listening_on, settings.listen_port.port(), "nothing else has the port");
        let pid = self.pid.clone();
        prop_assert_eq!(listening(&pid), vec![settings.listening_on.get()], "one session, listening where it says");
        let list = self.settled();
        let mut ids: Vec<TorrentId> = list.iter().map(|t| t.id).collect();
        let mut expected: Vec<TorrentId> = self.added.values().map(|a| a.id).collect();
        ids.sort();
        expected.sort();
        prop_assert_eq!(ids, expected, "every torrent added, and no other");
        for added in self.added.values_mut() {
            let t = list.iter().find(|t| t.id == added.id).unwrap();
            let running = matches!(t.status, Status::Downloading | Status::Seeding);
            let stopped = matches!(t.status, Status::Paused | Status::Done { .. });
            prop_assert!(running || stopped, "torrent {} is {:?}", t.id, t.status);
            prop_assert_eq!(running, added.running, "torrent {} as wanted: {:?}", t.id, t.status);
            let progress = t.content.and_then(|c| c.progress_bytes).unwrap_or(0);
            prop_assert!(progress >= added.progress, "torrent {}'s progress went down", t.id);
            added.progress = progress;
        }
        // The service hears of each snapshot on its own time.
        let downloading = list.iter().any(|t| matches!(t.status, Status::Downloading | Status::FetchingInfo | Status::Checking));
        let deadline = Instant::now() + Duration::from_secs(5);
        let want = self.stored.keep_awake && downloading;
        let mut held = keeps_awake(&pid);
        while held.is_some_and(|held| held != want) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
            held = keeps_awake(&pid);
        }
        prop_assert!(held.is_none_or(|held| held == want), "kept awake: {:?}, downloading: {}", held, downloading);
        Ok(())
    }

    /// Stops the service. A Mac it kept awake is let go by the stop, not by macOS once the process has
    /// gone: the service logs it before it exits, and from then on the system lists nothing. (That it
    /// comes before the engine's stop, which can be long, is `run::stop_tests`'.)
    /// It goes by the log because a stop can be over in 15 ms, sooner than `pmset` can look twice: a
    /// look before the service has read the request finds it held, and the next finds the service gone.
    fn stop(&mut self) -> Result<(), TestCaseError> {
        let pid = self.pid.clone();
        let kept_awake = keeps_awake(&pid) == Some(true);
        let logged_before = service_log().len();
        let since = || service_log().split_off(logged_before);
        self.client.shutdown().unwrap();
        // The socket goes last.
        while fake::serving() {
            if since().contains(LET_GO) {
                prop_assert_ne!(keeps_awake(&pid), Some(true), "let go, but still kept awake");
            }
            // Each look starts `pmset`: poll, don't spin.
            std::thread::sleep(Duration::from_millis(20));
        }
        if kept_awake {
            let log = since();
            let (let_go, stopped) = (log.find(LET_GO), log.find("Exiting: EngineStopped"));
            prop_assert!(stopped.is_some(), "its engine stopped");
            prop_assert!(let_go.is_some_and(|let_go| Some(let_go) < stopped), "still kept awake while the service stops");
            prop_assert!(!log.contains("can't release the power assertion"), "the system refused to let go");
        }
        self.client.wait_closed().unwrap();
        Ok(())
    }

    /// A download limit and the lowest upload limit set, then a restart; a torrent downloading (an
    /// odd pack, added or resumed), the setting off and on again, then a stop.
    fn end(&mut self) -> Result<(), TestCaseError> {
        self.run(Step::Limit { direction: Direction::Download, limit: SpeedLimit::new(2 << 20).ok() })?;
        self.run(Step::Limit { direction: Direction::Upload, limit: SpeedLimit::new(SpeedLimit::MIN).ok() })?;
        self.run(Step::Restart)?;
        self.run(Step::Add { pack: 1, paused: false })?;
        if !self.added[&1].running {
            let n = self.order.iter().position(|&p| p == 1).unwrap();
            self.run(Step::Resume(n))?;
        }
        self.run(Step::KeepAwake(Some(false)))?;
        self.run(Step::KeepAwake(Some(true)))?;
        prop_assert!(keeps_awake(&self.pid).is_none_or(|held| held), "kept awake before the stop");
        self.stop()
    }

    fn run(&mut self, step: Step) -> Result<(), TestCaseError> {
        let answer = match step {
            Step::Add { pack, paused } => {
                if !self.added.contains_key(&pack) {
                    let destination = AbsolutePath::new(self.root.join("content")).unwrap();
                    let source = AddSource::TorrentFile(self.torrents[pack].clone());
                    let added = self.client.add(source, paused, Some(destination)).unwrap();
                    self.added.insert(pack, Added { id: added.id, running: self.stored.start_new_torrents && !paused, progress: 0 });
                    self.order.push(pack);
                }
                self.client.settings().unwrap()
            }
            Step::Pause(n) | Step::Resume(n) => {
                if let Some(&pack) = self.order.get(n) {
                    let resume = matches!(step, Step::Resume(_));
                    let added = self.added.get_mut(&pack).unwrap();
                    // Settled first: a check that's running ends at a pause.
                    let command = if resume { TorrentCommand::Resume } else { TorrentCommand::Pause };
                    self.client.command(added.id, command).unwrap();
                    added.running = resume;
                }
                self.client.settings().unwrap()
            }
            Step::Destination(i) => {
                let folder = i.map(|i| folder(&self.root, i));
                self.stored.default_destination = folder.clone();
                let answer = self.client.set_setting(Setting::DefaultDestination(folder)).unwrap();
                prop_assert_eq!(service_pid(), self.pid.clone());
                answer
            }
            Step::MissingDestination => {
                let path = AbsolutePath::new(self.root.join("missing")).unwrap();
                let refused = self.client.set_setting(Setting::DefaultDestination(Some(path.clone())));
                let expected = Refusal::DefaultDestination { reason: Unavailable::FolderMissing { path } };
                prop_assert!(matches!(&refused, Err(Failure::Refused(r)) if *r == expected), "{:?}", refused);
                self.client.settings().unwrap()
            }
            Step::Port(n) => {
                let port = n.map(|n| self.pinned[n]);
                let (was, restarts) = (self.stored.listen_port.port(), engine_restarts());
                self.stored.listen_port = match port {
                    Some(port) => ListenPort::Pinned(port),
                    None => ListenPort::Picked(was),
                };
                let answer = self.client.set_setting(Setting::ListenPort(port)).unwrap();
                let moved = usize::from(self.stored.listen_port.port() != was);
                prop_assert_eq!(engine_restarts() - restarts, moved, "the engine restarts only to listen on another port");
                answer
            }
            Step::BadPort(text) => {
                prop_assert!(matches!(setting::port(&text), Err(ValueProblem::NotAPort | ValueProblem::PortOutOfRange)));
                self.client.settings().unwrap()
            }
            Step::Upnp(upnp) => {
                self.stored.upnp = upnp.unwrap_or(true);
                self.client.set_setting(Setting::Upnp(upnp)).unwrap()
            }
            Step::StartNewTorrents(on) => {
                self.stored.start_new_torrents = on.unwrap_or(true);
                self.client.set_setting(Setting::StartNewTorrents(on)).unwrap()
            }
            Step::KeepAwake(on) => {
                self.stored.keep_awake = on.unwrap_or(false);
                self.client.set_setting(Setting::KeepAwake(on)).unwrap()
            }
            Step::SeedRatio(ratio) => {
                self.stored.seeding.ratio = ratio;
                self.client.set_setting(Setting::SeedRatio(ratio)).unwrap()
            }
            Step::SeedTime(time) => {
                self.stored.seeding.time = time;
                self.client.set_setting(Setting::SeedTime(time)).unwrap()
            }
            Step::Limit { direction, limit } => {
                self.stored.speed_limits.set(direction, limit);
                self.client.set_setting(Setting::SpeedLimit { direction, limit }).unwrap()
            }
            Step::ConnectDuringRestart(n) => {
                let was = self.stored.listen_port.port();
                let port = if self.pinned[n] == was { self.pinned[(n + 1) % PINNED] } else { self.pinned[n] };
                self.stored.listen_port = ListenPort::Pinned(port);
                let mut changer = connect();
                let change = std::thread::spawn(move || changer.set_setting(Setting::ListenPort(Some(port))));
                let mut met = 0;
                while !change.is_finished() || met == 0 {
                    let started = Instant::now();
                    let mut other = connect();
                    let listed = other.list();
                    prop_assert!(listed.is_ok(), "a client meeting the restart was answered: {:?}", listed.err());
                    prop_assert!(started.elapsed() < Duration::from_secs(30), "and not timed out");
                    met += 1;
                }
                prop_assert_eq!(service_pid(), self.pid.clone(), "the same service");
                change.join().unwrap().unwrap()
            }
            Step::FolderWhilePinnedTaken { folder: i } => {
                // The test takes the port itself: one reserved, as it's picked again once let go.
                let port = self.spare[usize::from(self.stored.listen_port.port() == self.spare[0])];
                let held = std::net::TcpListener::bind((std::net::Ipv6Addr::UNSPECIFIED, port.get())).unwrap();
                let pinned = self.client.set_setting(Setting::ListenPort(Some(port))).unwrap();
                prop_assert_ne!(pinned.listening_on, port, "a temporary port while it's taken");
                let restarts = engine_restarts();
                let folder = folder(&self.root, i);
                let changed = self.client.set_setting(Setting::DefaultDestination(Some(folder.clone()))).unwrap();
                prop_assert_eq!(engine_restarts(), restarts, "a new folder doesn't restart the engine");
                prop_assert_eq!(changed.listening_on, pinned.listening_on, "and it listens where it did");
                prop_assert_eq!(listening(&self.pid), vec![pinned.listening_on.get()]);
                drop(held);
                self.stored.default_destination = Some(folder);
                self.stored.listen_port = ListenPort::Picked(port);
                let picked = self.client.set_setting(Setting::ListenPort(None)).unwrap();
                prop_assert_eq!(engine_restarts(), restarts + 1, "off the temporary port");
                picked
            }
            Step::Restart => {
                self.stop()?;
                self.client = connect();
                self.pid = service_pid();
                self.client.settings().unwrap()
            }
        };
        self.check(&answer)?;
        let now = self.client.settings().unwrap();
        self.check(&now)
    }
}

#[test]
fn settings_and_torrents_survive_changes_and_restarts() {
    // Each case starts a service, and many steps restart its engine: a few cases go a long way.
    let config = ProptestConfig { cases: 6, failure_persistence: None, ..ProptestConfig::default() };
    proptest!(config, |(steps in proptest::collection::vec(step(), 1..10))| {
        let dir = tempfile::tempdir().unwrap();
        let mut case = Case::new(dir.path());
        let defaults = Stored {
            default_destination: None,
            listen_port: case.stored.listen_port,
            upnp: true,
            start_new_torrents: true,
            keep_awake: false,
            speed_limits: SpeedLimits::default(),
            seeding: SeedingLimits::default(),
        };
        prop_assert_eq!(&case.stored, &defaults, "defaults");
        prop_assert!(matches!(case.stored.listen_port, ListenPort::Picked(_)), "picked at the first start");
        let first = case.client.settings().unwrap();
        case.check(&first)?;
        // The port picked at the first start came from the system's range, where any connection can
        // take it while the service restarts: from here on, pick a reserved one automatically.
        case.run(Step::Port(Some(0)))?;
        case.run(Step::Port(None))?;
        for step in steps {
            case.run(step)?;
        }
        case.end()?;
    });
}
