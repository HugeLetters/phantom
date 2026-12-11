//! The service: runs the [`Engine`] and serves `proto` requests on a Unix socket, one per data
//! dir, and keeps the settings. `run`'s loop owns its [`lifetime`]: it stops
//! [`IDLE_GRACE`](lifetime::IDLE_GRACE) after the last client disconnects, or when asked to, and
//! refuses every request while it stops; a stop that makes no progress for
//! [`proto::STOP_WITHIN`] exits without it, logged as an error ([`watch_stop`]). A new listening port or UPnP setting restarts the engine,
//! as librqbit can't change its listener while it runs: the lifetime's `Restarting`, during which
//! requests that need the engine wait and the others are answered. While a torrent downloads it
//! keeps the Mac awake, when the setting is on ([`awake`]).

use std::fs::{self, File, Permissions};
use std::io::IsTerminal;
use std::num::NonZeroU16;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use proto::{Refusal, Request, Response, ServiceError, Setting};
use settings_changes as rules;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::{mpsc, watch};
use tracing::{debug, info, warn};

use crate::{awake, engine, lifetime, settings, streaming};
use engine::{Destination, Engine, Failure};
use lifetime::{Admit, Command, Do, Event, Needs, Observed, State};
use proto::tolerant::Decoded;
use settings::Settings;
use settings::actor::{Effects, SettingsActor};

pub(crate) struct Service {
    /// The engine; empty while it restarts, when `main`'s loop holds it. A request takes a handle
    /// for as long as it's answered. Only `main`'s loop changes it.
    running: watch::Sender<Option<Arc<Running>>>,
    /// The engine a restart for new settings is stopping, while it waits for what's under way:
    /// Cancel move is its to answer meanwhile, as a Move waiting its turn is (ADR 0008).
    stopping: watch::Sender<Option<Arc<Running>>>,
    dir: PathBuf,
    /// The settings and each change of one that took effect, for `UndoSetting` (#221): owned by
    /// their actor, which takes the changes one at a time.
    settings: SettingsActor,
    /// [`proto::Configured::at`]: counts up with every change of the settings, and when a restart
    /// ends (the port it listens on is the new engine's), so every subscriber sends them again.
    configured: watch::Sender<u64>,
    /// The settings reset when `settings.json` was read, reported with the settings.
    reset: Vec<String>,
    /// Where the torrents' database was kept aside at the first start, reported to every client of
    /// this run: set once that start is over.
    records_set_aside: std::sync::OnceLock<Option<PathBuf>>,
    /// As `records_set_aside`: the names of the torrents whose records couldn't be read, from the first start.
    records_unreadable: std::sync::OnceLock<Vec<Option<String>>>,
    /// To `main`'s loop, which owns the lifetime.
    events: mpsc::UnboundedSender<Event>,
    /// The lifetime, as `main`'s loop last decided it.
    lifetime: watch::Receiver<State>,
    /// [`proto::files::exe_id`] of this executable, read once at startup.
    build_id: String,
    /// Keeps the Mac awake while a torrent downloads.
    awake: awake::KeepAwake,
    /// The files being streamed to players (#126).
    streaming: streaming::Streaming,
    /// The progress of a Shutdown's stop of the engine, once it has begun: a hello is answered with
    /// it ([`proto::Response::Stopping`]).
    stop_progress: std::sync::OnceLock<engine::Progress>,
}

/// The engine and the settings it was started with.
pub(crate) struct Running {
    pub(crate) engine: Engine,
    listening_on: NonZeroU16,
    /// The port setting it was started with, as clients see it.
    listen_port: proto::ListenPort,
    /// How many requests hold this engine now ([`Lease`]), for a restart to wait on.
    leases: watch::Sender<usize>,
}

/// How long a restart for new settings waits for the requests on the engine it stops: they're short,
/// so this is only for one that hangs.
const LEASES_WITHIN: Duration = Duration::from_secs(30);

/// A request's hold on the engine it runs on: a restart waits until every one is dropped.
pub(crate) struct Lease {
    running: Arc<Running>,
}

impl Lease {
    fn new(running: Arc<Running>) -> Self {
        running.leases.send_modify(|held| *held += 1);
        Self { running }
    }
}

impl std::ops::Deref for Lease {
    type Target = Running;
    fn deref(&self) -> &Running {
        &self.running
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.running.leases.send_modify(|held| *held -= 1);
    }
}

impl Running {
    fn new(engine: Engine, listening_on: NonZeroU16, listen_port: proto::ListenPort) -> Self {
        Self { engine, listening_on, listen_port, leases: watch::channel(0).0 }
    }

    /// Starts the engine as `settings` say, deciding the port ([`settings::start_listening`]),
    /// with the Moves the engine before it didn't start (a restart for new settings) waiting their
    /// turn. A port newly picked is in `settings` once it has started, not saved: the caller keeps
    /// it ([`settings::save`]), so a start that fails keeps nothing of it (#771).
    pub(crate) async fn start(dir: &std::path::Path, settings: &mut Settings, carried: engine::Carried) -> Result<Self> {
        let settings::Listening { on: port, sent: listen_port, setting } = settings::start_listening(settings.listen_port)?;
        info!(port, upnp = settings.upnp, "peer listener");
        let engine = Engine::start(engine::Config {
            data_dir: dir.to_owned(),
            download_dir: download_dir(),
            listen_port: port.get(),
            upnp: settings.upnp,
            offline: false,
            size_check_every: Duration::from_secs(5),
            poll_every: engine::POLL_EVERY,
            trash: engine::system_trash(),
            speed_limits: settings.speed_limits,
            seeding: settings.seeding.into(),
        })
        .await?;
        engine.set_default_destination(settings.default_destination.clone()).await;
        engine.resume(carried).await;
        settings.listen_port = setting;
        Ok(Self::new(engine, port, listen_port))
    }
}

/// What the stream server asks of the service: the engine that runs now.
impl streaming::Files for Service {
    async fn file(&self, id: proto::TorrentId, file: usize) -> Result<Option<engine::Source>, Failure> {
        self.running().await?.engine.stream(id, file).await
    }
}

/// What the settings' actor asks of the service: all it reaches of it.
impl Effects for Service {
    fn engine(&self) -> impl Future<Output = Result<Lease, Refusal>> + Send {
        self.running()
    }

    fn client_settings(&self, running: &Running) -> proto::Settings {
        self.settings(running)
    }

    fn configured(&self) -> u64 {
        self.configured.send_modify(|at| *at += 1);
        *self.configured.borrow()
    }

    fn keep_awake(&self, on: bool) {
        self.awake.set(on);
    }

    /// Asks at once; what it returns waits.
    fn ask_restart(&self) -> impl Future<Output = ()> + Send {
        let _ = self.events.send(Event::Command(Command::Restart));
        let mut lifetime = self.lifetime.clone();
        async move {
            let _ = lifetime.wait_for(lifetime::restart_gone).await;
        }
    }

    fn start(&self, settings: &mut Settings, carried: engine::Carried) -> impl Future<Output = Result<Running>> + Send {
        Running::start(&self.dir, settings, carried)
    }
}

impl Service {
    fn observe(&self, what: Observed) {
        let _ = self.events.send(Event::Observed { what, at: Instant::now() });
    }

    /// Whether a request that needs nothing that restarts is answered: refused once the service
    /// is stopping.
    fn admit(&self) -> Result<(), Refusal> {
        match lifetime::admit(&self.lifetime.borrow(), Needs::Nothing) {
            Admit::Now | Admit::Wait => Ok(()),
            Admit::Refused(refusal) => Err(refusal),
        }
    }

    /// The engine, for a request that needs it: at once, or once a restart is over; refused once
    /// the service is stopping.
    pub(crate) async fn running(&self) -> Result<Lease, Refusal> {
        let mut lifetime = self.lifetime.clone();
        loop {
            let admitted = lifetime::admit(&lifetime.borrow_and_update(), Needs::Engine);
            match admitted {
                Admit::Refused(refusal) => return Err(refusal),
                // Between the state and the slot, a restart may just have taken it.
                Admit::Now => {
                    if let Some(running) = self.running.borrow().clone() {
                        return Ok(Lease::new(running));
                    }
                }
                Admit::Wait => {}
            }
            if lifetime.changed().await.is_err() {
                return Err(Refusal::Stopping);
            }
        }
    }

    /// Cancel move while a restart for new settings stops the engine: that engine's to answer, as
    /// its Moves waiting their turn are, till it hands them to the next (none: once it has, or for
    /// any other command).
    async fn cancel_while_restarting(
        &self,
        ids: &[proto::TorrentId],
        command: &proto::TorrentCommand,
    ) -> Option<Vec<(proto::TorrentId, engine::Failure)>> {
        if *command != proto::TorrentCommand::CancelMove {
            return None;
        }
        let stopping = self.stopping.borrow().clone()?;
        stopping.engine.commands(ids.to_vec(), proto::TorrentCommand::CancelMove).await.ok()
    }

    /// Stops the engine, if one runs (none yet at the service's start), and has the settings'
    /// actor start it with the settings as they are now, and keep the port it picks. In-flight requests on the old engine finish first: they're short, as an add
    /// fetches its .torrent before it takes the engine.
    async fn restart(&self) -> bool {
        let old = self.running.send_replace(None);
        // It waits only for what's under way; the Moves waiting their turn go on in the next.
        let carried = match old {
            Some(old) => {
                // Cancel move is its to answer from the moment it's out of `running`.
                self.stopping.send_replace(Some(old.clone()));
                let mut idle = old.leases.subscribe();
                let _ = tokio::time::timeout(LEASES_WITHIN, idle.wait_for(|held| *held == 0)).await;
                let carried = old.engine.stop_to_restart().await;
                self.stopping.send_replace(None);
                carried
            }
            None => Default::default(),
        };
        // The settings' actor starts it, from the change it's carrying out: it waits for this.
        match self.settings.start(carried).await {
            Ok(running) => {
                let _ = self.records_set_aside.set(running.engine.records_set_aside().map(Into::into));
                let _ = self.records_unreadable.set(running.engine.records_unreadable().to_vec());
                self.running.send_replace(Some(Arc::new(running)));
                self.configured.send_modify(|at| *at += 1);
                true
            }
            Err(e) => {
                warn!(error = %format!("{e:#}"), "the engine didn't start: stopping");
                false
            }
        }
    }
}

// Two workers, not one per core (#937): more cost threads and memory and saved no CPU. Anything that
// waits on the disk steps off its worker (`block_in_place`, `spawn_blocking`, a drive's own thread).
pub fn main() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let ended = runtime.block_on(serve_until_stopped());
    // Not for a read or write its drive never answers (#1116).
    runtime.shutdown_timeout(RUNS_OUT_WITHIN);
    ended
}

/// How long what still runs once the service stopped is waited for.
const RUNS_OUT_WITHIN: Duration = Duration::from_secs(2);

async fn serve_until_stopped() -> Result<()> {
    use tracing_subscriber::layer::SubscriberExt as _;
    use tracing_subscriber::util::SubscriberInitExt as _;
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| crate::log::DEFAULT_FILTER.into()))
        // No color codes when logging to service.log.
        .with_ansi(std::io::stderr().is_terminal())
        // Stderr, which caps service.log (#573).
        .with_writer(|| crate::log::Stderr)
        .finish()
        // librqbit's UPnP lines, once each (#818).
        .with(crate::log::Repeats::default())
        .init();

    let dir = proto::files::data_dir();
    fs::create_dir_all(&dir)?;
    // Only our user may reach the socket inside.
    fs::set_permissions(&dir, Permissions::from_mode(0o700))?;

    let observed = |what| Event::Observed { what, at: Instant::now() };
    let mut state = State::Starting;
    // Held until the process is gone, however it ends: guarantees a single service per data dir, and that
    // none starts while a write of this one's that its drive doesn't answer (#1116) can still land.
    let Some(lock) = acquire_lock(proto::files::lock_path()).await? else {
        info!("another service is running, exiting: {:?}", lifetime::decide(&state, &observed(Observed::LockHeld)));
        return Ok(());
    };

    std::mem::forget(lock);

    // Before the socket is bound, so a client that connects is answered at once: a hash of the whole
    // executable (a build without a build id) behind the bind left its first hello unanswered
    // for seconds on a busy machine (#746).
    let exe = std::env::current_exe()?;
    let build_id = tokio::task::spawn_blocking(move || proto::files::exe_id(&exe)).await??;

    let Decoded { value: settings, reset } = settings::load(&dir)?;
    let awake = awake::KeepAwake::start(settings.keep_awake);

    // Before the socket is bound: a client may tell the service to quit (SIGTERM) as soon as it's
    // on the socket, and a signal before these would end it unhandled, without its stop.
    let mut sigterm = signal(SignalKind::terminate())?;
    let mut sigint = signal(SignalKind::interrupt())?;
    // Before the engine starts, which waits on the disk (the records' commits, each flushed to
    // it): a client that started this service is answered at once, and its requests wait for
    // the engine as they do while it restarts (#746).
    let socket = proto::files::socket_path();
    let _ = fs::remove_file(&socket);
    let listener = UnixListener::bind(&socket)?;
    info!(socket = %socket.display(), pid = std::process::id(), "service listening");

    let (events, mut inbox) = mpsc::unbounded_channel();
    // Restarting, with no engine yet: the loop starts the first one as it does every other.
    state = lifetime::decide(&state, &observed(Observed::Ready)).expect("observed");
    let (lifetime, published) = watch::channel(state.clone());
    let (settings, actor) = SettingsActor::new(rules::State::new(settings, started_at()), dir.clone());
    let service = Arc::new(Service {
        running: watch::channel(None).0,
        stopping: watch::channel(None).0,
        dir,
        settings,
        configured: watch::channel(started_at()).0,
        reset,
        records_set_aside: std::sync::OnceLock::new(),
        records_unreadable: std::sync::OnceLock::new(),
        events,
        lifetime: published,
        build_id,
        awake,
        streaming: Default::default(),
        stop_progress: std::sync::OnceLock::new(),
    });

    tokio::spawn(actor.run(Arc::downgrade(&service)));
    // Accepts on its own, so a client arriving while the engine stops is refused, not left waiting.
    tokio::spawn(accept(listener, service.clone()));
    tokio::spawn(follow_torrents(service.clone()));
    while state != State::Exiting {
        let event = match lifetime::next(&state) {
            Some(Do::StopEngine) => {
                service.stop_engine(&socket, Patience::SHUTDOWN, every(LOOK_EVERY), || crate::platform::exit_now(1)).await;
                observed(Observed::EngineStopped)
            }
            // Meanwhile `serve` tasks read the published state: they answer what needs no engine,
            // and hold the rest; connections opening and closing wait in the inbox.
            Some(Do::RestartEngine) => observed(Observed::EngineRestarted { ok: service.restart().await }),
            wake => {
                let due = async {
                    match wake {
                        Some(Do::WakeAt(at)) => tokio::time::sleep_until(at.into()).await,
                        _ => std::future::pending().await,
                    }
                };
                tokio::select! {
                    Some(event) = inbox.recv() => event,
                    _ = due => observed(Observed::Tick),
                    _ = sigterm.recv() => { info!("SIGTERM"); Event::Command(Command::Shutdown) }
                    _ = sigint.recv() => { info!("SIGINT"); Event::Command(Command::Shutdown) }
                }
            }
        };
        // Only a request, which `serve` decides on its own, can be refused.
        if let Ok(decided) = lifetime::decide(&state, &event) {
            if decided != state && matches!(decided, State::Stopping | State::Exiting) {
                match &event {
                    Event::Command(command) => info!("{decided:?}: {command:?}"),
                    Event::Observed { what, .. } => info!("{decided:?}: {what:?}"),
                }
            } else if decided != state {
                debug!("{decided:?} after {event:?}");
            }
            state = decided;
            lifetime.send_replace(state.clone());
        }
    }

    // The socket goes last: until then a client meets a service that refuses, and waits for it to go.
    let _ = fs::remove_file(&socket);
    info!("stopped");
    Ok(())
}

/// How often a stop's watchdog looks at its progress.
const LOOK_EVERY: Duration = Duration::from_secs(1);

/// How long a stop may go without progress before the watchdog logs it.
const WARN_AFTER: Duration = Duration::from_secs(10);

const _: () = assert!(WARN_AFTER.as_secs() < proto::STOP_WITHIN.as_secs(), "logged before it exits");

/// What a stop's watchdog goes by ([`watch_stop`]): how many looks in a row without progress make
/// it warn, and then exit.
#[derive(Clone, Copy)]
struct Patience {
    warn_after: u64,
    exit_after: u64,
}

/// What a watchdog does after some looks in a row without progress.
#[derive(Debug, PartialEq)]
enum Verdict {
    Waits,
    Warns,
    Exits,
}

impl Patience {
    fn verdict(self, still: u64) -> Verdict {
        match still {
            n if n >= self.exit_after => Verdict::Exits,
            n if n == self.warn_after => Verdict::Warns,
            _ => Verdict::Waits,
        }
    }

    /// A Shutdown's: [`WARN_AFTER`], then [`proto::STOP_WITHIN`], without progress.
    const SHUTDOWN: Self =
        Self { warn_after: WARN_AFTER.as_secs() / LOOK_EVERY.as_secs(), exit_after: proto::STOP_WITHIN.as_secs() / LOOK_EVERY.as_secs() };
}

/// Each look of a watchdog on the wall clock: `every` apart, until the stop is over.
fn every(every: Duration) -> impl FnMut(&std::sync::mpsc::Receiver<()>) -> bool + Send + 'static {
    move |over| matches!(over.recv_timeout(every), Err(std::sync::mpsc::RecvTimeoutError::Timeout))
}

/// Looks a test makes one at a time: each sent is one, and a send returns only once the watchdog
/// is done with the look before it (it fails once the watchdog has exited).
#[cfg(test)]
fn looks_by_hand() -> (std::sync::mpsc::SyncSender<()>, impl FnMut(&std::sync::mpsc::Receiver<()>) -> bool + Send + 'static) {
    let (look, looks) = std::sync::mpsc::sync_channel(0);
    (look, move |_: &std::sync::mpsc::Receiver<()>| looks.recv().is_ok())
}

/// A stop being watched ([`watch_stop`]): it's over once this is dropped.
#[must_use = "dropping it says the stop is over"]
struct Watched {
    _over: std::sync::mpsc::Sender<()>,
}

/// Watches a stop from its own thread: at each `look` (which waits for the next, given what says
/// the stop is over, and is false once it is) it reads `progress`; once it stays the same for
/// `patience`'s looks in a row it logs a warning, then an error, and calls `exit`.
/// It exists for a stop held up by a call that never returns, such as a read that waits in the
/// kernel on a macOS privacy prompt nobody answers. A long stop that goes on (a Delete of many
/// files, a slow trash) keeps making progress, so it isn't cut short. Exiting leaves the disk as a
/// crash would, and the next start recovers from that. Its own thread and the wall clock: a runtime
/// worker held in such a call can keep the runtime's timers from firing.
fn watch_stop(
    progress: engine::Progress,
    patience: Patience,
    mut look: impl FnMut(&std::sync::mpsc::Receiver<()>) -> bool + Send + 'static,
    exit: impl FnOnce() + Send + 'static,
) -> Watched {
    let (over, watched) = std::sync::mpsc::channel::<()>();
    let watches = move || {
        let (mut seen, mut still) = (progress.so_far(), 0);
        while look(&watched) {
            let now = progress.so_far();
            if now != seen {
                (seen, still) = (now, 0);
                continue;
            }
            still += 1;
            let secs = still * LOOK_EVERY.as_secs();
            match patience.verdict(still) {
                Verdict::Waits => {}
                Verdict::Warns => warn!(secs, "the engine's stop has made no progress for a while"),
                Verdict::Exits => {
                    // The stop ended in the meantime (the watch was dropped): nothing to exit from.
                    if matches!(watched.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected)) {
                        return;
                    }
                    tracing::error!(
                        secs,
                        "the engine's stop made no progress: exiting without it, which leaves its torrents as after a crash"
                    );
                    exit();
                    return;
                }
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("phantom-stop-watch".into()).spawn(watches) {
        warn!(error = %e, "the stop goes unwatched");
    }
    Watched { _over: over }
}

impl Service {
    /// A Shutdown's stop of the engine, under [`watch_stop`]: one that makes no progress for
    /// `patience`'s looks has the service exit without it (`exit`), its socket removed first, so a
    /// client starts another service rather than wait on this one.
    async fn stop_engine(
        &self,
        socket: &std::path::Path,
        patience: Patience,
        look: impl FnMut(&std::sync::mpsc::Receiver<()>) -> bool + Send + 'static,
        exit: impl FnOnce() + Send + 'static,
    ) {
        let progress = self.running.borrow().as_ref().map(|r| r.engine.progress()).unwrap_or_default();
        let _ = self.stop_progress.set(progress.clone());
        let socket = socket.to_owned();
        let watched = watch_stop(progress, patience, look, move || {
            let _ = fs::remove_file(&socket);
            exit();
        });
        self.awake.stop().await;
        self.streaming.close();
        let running = self.running.send_replace(None);
        if let Some(running) = running {
            running.engine.stop().await;
        }
        drop(watched);
    }
}

/// Tells [`awake`] whether some torrent is downloading, and [`streaming`] which are in the list, from
/// every snapshot the engine publishes, across its restarts; ends once the service stops.
async fn follow_torrents(service: Arc<Service>) {
    while let Ok(running) = service.running().await {
        // Its snapshots, not the engine: holding that would keep a restart waiting.
        let mut published = running.engine.subscribe();
        drop(running);
        loop {
            {
                let now = published.borrow_and_update();
                service.awake.downloading(now.downloading());
                service.streaming.keep(|id| now.lists(id));
            }
            // That engine stopped: it's restarting, or the service is stopping.
            if published.changed().await.is_err() {
                break;
            }
        }
    }
}

/// Now, in nanoseconds since 1970: what this service's counts start from, so a later one's are
/// larger.
fn started_at() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64)
}

/// librqbit's own folder; every add names its destination, so nothing goes here. A fresh data dir
/// has no default destination, so an isolated service never adds into the user's folders either.
fn download_dir() -> PathBuf {
    std::env::var_os("PHANTOM_DOWNLOAD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").expect("HOME is not set")).join("Downloads"))
}

/// Waits briefly for the lock: a previous service lets it go just after removing its socket.
async fn acquire_lock(path: PathBuf) -> Result<Option<File>> {
    let file = File::create(path)?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if file.try_lock().is_ok() {
            return Ok(Some(file));
        }
        if std::time::Instant::now() > deadline {
            return Ok(None);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn accept(listener: UnixListener, service: Arc<Service>) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(serve(stream, service.clone()));
            }
            Err(e) => warn!(error = %e, "accept failed"),
        }
    }
}

async fn serve(stream: UnixStream, service: Arc<Service>) {
    service.observe(Observed::Opened);
    if let Err(e) = serve_requests(stream, &service).await {
        warn!(error = %e, "client connection failed");
    }
    service.observe(Observed::Closed);
}

/// A request as a debug line says it: its kind, and for a command which, never what it carries (a
/// source, a path, a setting's value).
fn request_name(request: &Request) -> String {
    match request {
        Request::Torrents { ids, command } => {
            let shown = format!("{command:?}");
            let name = shown.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default();
            format!("Torrents {name} ids={ids:?}")
        }
        other => {
            let shown = format!("{other:?}");
            shown.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or_default().to_string()
        }
    }
}

async fn serve_requests(stream: UnixStream, service: &Arc<Service>) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    while let Some(line) = lines.next_line().await? {
        let request = serde_json::from_str::<Request>(&line);
        if let Ok(request) = &request {
            debug!(request = %request_name(request), "request");
        }
        // A change answers for its own restart, even one that failed and stops the service.
        let changes = matches!(request, Ok(Request::SetSetting { .. } | Request::UndoSetting));
        let hello = matches!(request, Ok(Request::Hello));
        let response = match (request, service.admit()) {
            (Err(e), _) => Response::Error { error: ServiceError::BadRequest { detail: e.to_string() } },
            (Ok(_), Err(refusal)) => service.refused(hello, refusal),
            (Ok(Request::Shutdown), Ok(())) => {
                // Closed only once the service refuses: a client that saw it close and connects
                // again meets one that's going, never this one answering.
                let mut lifetime = service.lifetime.clone();
                let _ = service.events.send(Event::Command(Command::Shutdown));
                while lifetime::admit(&lifetime.borrow_and_update(), Needs::Nothing) != Admit::Refused(Refusal::Stopping) {
                    if lifetime.changed().await.is_err() {
                        break;
                    }
                }
                return Ok(());
            }
            (Ok(Request::Subscribe { watching }), Ok(())) => return stream_snapshots(lines, writer, service, watching).await,
            (Ok(request), Ok(())) => service.handle(request).await.unwrap_or_else(|failure| match failure {
                Failure::Refused(refusal) => Response::Refused(refusal),
                Failure::Error(error) => Response::Error { error },
            }),
        };
        // One that met the engine stopping is refused as the rest are from then on.
        let response = match service.admit() {
            Err(refusal) if !changes => service.refused(hello, refusal),
            _ => response,
        };
        let mut out = serde_json::to_vec(&response)?;
        out.push(b'\n');
        writer.write_all(&out).await?;
    }
    Ok(())
}

/// Sends `out` as one line.
async fn send(writer: &mut tokio::net::unix::OwnedWriteHalf, out: &Response) -> Result<()> {
    let mut line = serde_json::to_vec(out)?;
    line.push(b'\n');
    Ok(writer.write_all(&line).await?)
}

/// A subscribed connection: the latest snapshot at once, then after each change, at most every
/// [`proto::SNAPSHOTS_EVERY`] (`watch` keeps only the latest, so a slow client skips), and at once when
/// it subscribes again. Ends when the client closes it; when the service stops it's told so, as a
/// refusal. A client that reads nothing, so a write waits, is closed instead once the service
/// stops: there's no room left on its socket to tell it. Across a restart of the engine it waits
/// for the new one, then sends its first snapshot at once: a new epoch.
async fn stream_snapshots(
    mut lines: tokio::io::Lines<BufReader<tokio::net::unix::OwnedReadHalf>>,
    mut writer: tokio::net::unix::OwnedWriteHalf,
    service: &Service,
    mut watching: Vec<proto::TorrentId>,
) -> Result<()> {
    // Its snapshots, not the engine: holding that would keep a restart waiting.
    let mut published = match service.running().await {
        Ok(running) => running.engine.subscribe(),
        Err(refusal) => return send(&mut writer, &Response::Refused(refusal)).await,
    };
    let mut lifetime = service.lifetime.clone();
    let mut configured = service.configured.subscribe();
    // What it last sent: (epoch, version, watching, settings at). `None`: send whatever is latest.
    let mut sent = None;
    loop {
        let mut snapshot =
            published.borrow_and_update().for_client(
                &watching,
                &service.reset,
                service.records_set_aside.get().and_then(Option::as_deref),
                service.records_unreadable.get().map_or(&[], Vec::as_slice),
            );
        configured.mark_unchanged();
        snapshot.settings = service.configured_now();
        // Not one it has: e.g. woken by another client connecting.
        let this = (snapshot.epoch, snapshot.version, watching.clone(), snapshot.settings.as_ref().map(|c| c.at));
        if sent.as_ref() != Some(&this) {
            sent = Some(this);
            let out = Response::Snapshot(snapshot);
            tokio::select! {
                sent = send(&mut writer, &out) => sent?,
                () = stopping(&mut lifetime, service) => return Ok(()),
            }
        }
        let next_at = tokio::time::Instant::now() + proto::SNAPSHOTS_EVERY;
        tokio::select! {
            line = lines.next_line() => match line? {
                None => return Ok(()),
                Some(line) => match serde_json::from_str::<Request>(&line) {
                    Ok(Request::Subscribe { watching: now }) => {
                        watching = now;
                        sent = None;
                    }
                    Ok(other) => bail!("only Subscribe on a subscribed connection, not {other:?}"),
                    Err(e) => bail!("bad request: {e}"),
                },
            },
            // A change of the settings shows at once (the sheet a person is looking at follows it).
            Ok(()) = configured.changed() => {}
            changed = published.changed() => match changed {
                Ok(()) => tokio::time::sleep_until(next_at).await,
                // That engine stopped: it's restarting, or the service is stopping.
                Err(_) => match service.running().await {
                    Ok(running) => published = running.engine.subscribe(),
                    Err(refusal) => return send(&mut writer, &Response::Refused(refusal)).await,
                },
            },
            () = stopping(&mut lifetime, service) => {
                let refusal = service.admit().expect_err("stopping");
                return send(&mut writer, &Response::Refused(refusal)).await;
            }
        }
    }
}

/// Returns once the service stops admitting requests; never if its lifetime can't change any more.
async fn stopping(lifetime: &mut watch::Receiver<State>, service: &Service) {
    loop {
        if service.admit().is_err() {
            return;
        }
        if lifetime.changed().await.is_err() {
            return std::future::pending().await;
        }
    }
}

impl Service {
    /// What a request refused with `refusal` is answered: a `hello` refused as stopping, with how
    /// far the stop has got, so a client that asked for it waits while it goes on (#625).
    fn refused(&self, hello: bool, refusal: Refusal) -> Response {
        match refusal {
            Refusal::Stopping if hello => Response::Stopping { progress: self.stop_progress.get().map_or(0, engine::Progress::so_far) },
            refusal => Response::Refused(refusal),
        }
    }

    async fn handle(self: &Arc<Self>, request: Request) -> Result<Response, Failure> {
        Ok(match request {
            Request::Hello => Response::Hello { build_id: self.build_id.clone(), service_version: env!("CARGO_PKG_VERSION").into() },
            Request::Add { source, paused, destination } => {
                let default = self.settings.now().settings.default_destination;
                let path = destination.or(default).ok_or(Refusal::NoDestination)?;
                let destination = Destination::parse(path).map_err(|reason| Refusal::Destination { reason })?;
                // Before taking the engine: a slow download holds nothing a restart waits for.
                let source = engine::fetched(source).await?;
                Response::Added(self.running().await?.engine.add(source, paused, destination).await?)
            }
            Request::Torrents { ids, command } => {
                let failed = match self.cancel_while_restarting(&ids, &command).await {
                    Some(failed) => failed,
                    None => self.running().await?.engine.commands(ids, command).await?,
                };
                let failed = failed.into_iter().map(|(id, failure)| proto::TorrentFailed { id, failure: failure.into() }).collect();
                Response::Commanded { failed }
            }
            Request::Moves { to, moves } => {
                // The engine let go of once they're sent: a restart for new settings waits for
                // every handle, and a batch is answered only once its last Move is over.
                let answer = self.running().await?.engine.send_moves(to, moves).await?;
                let failed = answer.await?;
                let failed = failed.into_iter().map(|(id, failure)| proto::TorrentFailed { id, failure: failure.into() }).collect();
                Response::Commanded { failed }
            }
            Request::Clashes { ids, to, names } => {
                Response::Clashes { clashing: self.running().await?.engine.clashes_named(ids, to, names).await? }
            }
            Request::FreeName { id, to } => Response::FreeName { name: self.running().await?.engine.free_name(id, to).await? },
            Request::FreePlaces { id, to } => Response::FreePlaces { to: self.running().await?.engine.free_places(id, to).await? },
            Request::Stream { id, file } => Response::Stream { url: self.streaming.url(self, id, file).await? },
            Request::Undo => Response::Undone(self.running().await?.engine.undo().await?),
            Request::Subscribe { .. } => unreachable!("handled by serve_requests"),
            Request::Reach => Response::Reach(self.running().await?.engine.reach()),
            Request::Settings => Response::Settings(self.settings(&*self.running().await?)),
            Request::SetSetting { setting, by } => Response::SettingSet(self.set(setting, by).await?),
            Request::UndoSetting => Response::SettingUndone(self.undo_setting().await?),
            Request::Shutdown => unreachable!("handled by serve_requests"),
        })
    }

    /// The settings and their changes as subscribers see them; `None` while the engine restarts,
    /// when the port it listens on isn't known (the next ones count up once it's back).
    fn configured_now(&self) -> Option<proto::Configured> {
        let running = self.running.borrow().clone()?;
        let at = *self.configured.borrow();
        let now = self.settings.now();
        Some(proto::Configured { at, settings: self.view(&running, &now.settings), changes: now.changes.listed() })
    }

    fn settings(&self, running: &Running) -> proto::Settings {
        self.view(running, &self.settings.now().settings)
    }

    /// `settings` as clients see them, with what `running` listens on and reaches.
    fn view(&self, running: &Running, settings: &Settings) -> proto::Settings {
        proto::Settings {
            default_destination: settings.default_destination.clone(),
            default_destination_unavailable: running.engine.default_unavailable(),
            listen_port: running.listen_port,
            listening_on: running.listening_on,
            upnp: settings.upnp,
            keep_awake: settings.keep_awake,
            speed_limits: settings.speed_limits,
            seeding: settings.seeding,
            reset: self.reset.clone(),
            records_set_aside: self.records_set_aside.get().cloned().flatten(),
        }
    }

    /// The settings and their changes now.
    #[cfg(test)]
    fn rules(&self) -> rules::State {
        self.settings.now()
    }

    /// Changes one setting ([`settings::actor`]); one that changes the listener or UPnP is
    /// answered once the engine is back.
    async fn set(&self, setting: Setting, by: Option<u64>) -> Result<proto::SettingSet, Failure> {
        self.settings.set(setting, by).await
    }

    /// Undoes the newest settings change ([`settings::actor`]).
    async fn undo_setting(&self) -> Result<proto::SettingUndone, Failure> {
        self.settings.undo().await
    }
}

#[cfg(test)]
mod set_tests {
    use proptest::prelude::*;
    use proto::{Direction, SettingName, SpeedLimit};
    use settings_changes::restored;

    use super::*;

    /// A service in `dir`, its lifetime `state`, running `running` if any, with its settings'
    /// actor.
    pub(super) fn service(dir: &std::path::Path, state: State, running: Option<Arc<Running>>) -> Arc<Service> {
        let (events, _) = mpsc::unbounded_channel();
        let (_, lifetime) = watch::channel(state);
        let (settings, actor) = SettingsActor::new(rules::State::new(Settings::default(), 1), dir.to_owned());
        let service = Arc::new(Service {
            running: watch::channel(running).0,
            stopping: watch::channel(None).0,
            dir: dir.to_owned(),
            settings,
            configured: watch::channel(1).0,
            reset: Vec::new(),
            records_set_aside: std::sync::OnceLock::new(),
            records_unreadable: std::sync::OnceLock::new(),
        records_unreadable: std::sync::OnceLock::new(),
            events,
            lifetime,
            build_id: String::new(),
            awake: awake::KeepAwake::start(false),
            streaming: Default::default(),
            stop_progress: std::sync::OnceLock::new(),
        });
        tokio::spawn(actor.run(Arc::downgrade(&service)));
        service
    }

    /// A service with an offline engine running, and that engine.
    pub(super) async fn with_engine(dir: &std::path::Path) -> (Arc<Service>, Arc<Running>) {
        let engine = Engine::start(engine::Config {
            data_dir: dir.to_owned(),
            download_dir: dir.join("downloads"),
            listen_port: 0,
            upnp: false,
            offline: true,
            size_check_every: Duration::from_secs(5),
            poll_every: engine::POLL_EVERY,
            trash: engine::system_trash(),
            speed_limits: Default::default(),
            seeding: Default::default(),
        })
        .await
        .unwrap();
        let port = NonZeroU16::new(51413).unwrap();
        let running = Arc::new(Running::new(engine, port, proto::ListenPort::Picked(port)));
        (service(dir, State::Idle { since: Instant::now() }, Some(running.clone())), running)
    }

    /// A restart waits for the requests that hold the engine, and goes on the moment the last lets go.
    #[tokio::test]
    async fn a_restart_waits_until_the_last_request_lets_go() {
        let dir = tempfile::tempdir().unwrap();
        let (service, running) = with_engine(dir.path()).await;
        let (first, second) = (service.running().await.unwrap(), service.running().await.unwrap());
        let mut idle = running.leases.subscribe();
        assert_eq!(*idle.borrow(), 2);
        drop(first);
        assert!(tokio::time::timeout(Duration::from_millis(100), idle.wait_for(|held| *held == 0)).await.is_err());
        let waited = tokio::spawn(async move { idle.wait_for(|held| *held == 0).await.map(|_| ()) });
        drop(second);
        tokio::time::timeout(Duration::from_secs(20), waited).await.expect("it went on at the last drop").unwrap().unwrap();
        let _ = (service, running);
    }

    /// A restart whose engine doesn't start keeps nothing of that start: `settings.json`'s port
    /// is the one it had, though the start picked another, as the one it had was taken (#771).
    #[tokio::test]
    async fn a_failed_restart_leaves_the_saved_port_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let first = tempfile::tempdir().unwrap();
        // The port saved, taken meanwhile: a start picks another.
        let taken = std::net::TcpListener::bind((std::net::Ipv6Addr::UNSPECIFIED, 0)).unwrap();
        let port = NonZeroU16::new(taken.local_addr().unwrap().port()).unwrap();
        let saved = Settings { listen_port: settings_changes::port::State::Picked(port), ..Settings::default() };
        settings::save(&saved, dir.path()).unwrap();
        // The next engine can't start: its session folder is a file.
        std::fs::write(dir.path().join("session"), b"").unwrap();

        let (_, running) = with_engine(first.path()).await;
        let (events, mut inbox) = mpsc::unbounded_channel();
        let (lifetime, published) = watch::channel(State::Idle { since: Instant::now() });
        let (settings, actor) = SettingsActor::new(rules::State::new(saved.clone(), 1), dir.path().to_owned());
        let service = Arc::new(Service {
            running: watch::channel(Some(running)).0,
            stopping: watch::channel(None).0,
            dir: dir.path().to_owned(),
            settings,
            configured: watch::channel(1).0,
            reset: Vec::new(),
            records_set_aside: std::sync::OnceLock::new(),
            records_unreadable: std::sync::OnceLock::new(),
        records_unreadable: std::sync::OnceLock::new(),
            events,
            lifetime: published,
            build_id: String::new(),
            awake: awake::KeepAwake::start(false),
            streaming: Default::default(),
            stop_progress: std::sync::OnceLock::new(),
        });
        tokio::spawn(actor.run(Arc::downgrade(&service)));
        // `main`'s loop, for a restart alone.
        let looping = service.clone();
        tokio::spawn(async move {
            while let Some(event) = inbox.recv().await {
                if event == Event::Command(Command::Restart) {
                    lifetime.send_replace(State::Restarting { clients: 0, stop: false });
                    let ok = looping.restart().await;
                    lifetime.send_replace(if ok { State::Idle { since: Instant::now() } } else { State::Stopping });
                }
            }
        });

        let answer = service.settings.set(Setting::Upnp(Some(false)), None).await;
        assert!(matches!(answer, Err(Failure::Error(ServiceError::NotRestarted { .. }))), "{answer:?}");
        let kept = settings::load(dir.path()).unwrap().value;
        assert_eq!(kept, Settings { upnp: false, ..saved }, "the change is saved, the port as it was");
        drop(taken);
    }

    #[derive(Debug)]
    enum Answer {
        Set(proto::SettingSet),
        Undone(proto::SettingChange),
    }

    /// Two clients, 1 and 2, each on its own task sending its steps (a change, or an undo for
    /// `None`) one after another, as over its own connection: every step with who sent it and
    /// its answer.
    async fn two_clients(
        service: &Arc<Service>,
        clients: [Vec<Option<Setting>>; 2],
    ) -> Vec<(Option<Setting>, u64, Result<Answer, Failure>)> {
        let tasks = clients.into_iter().zip(1..).map(|(steps, by)| {
            let service = service.clone();
            tokio::spawn(async move {
                let mut answered = Vec::new();
                for step in steps {
                    let request = match &step {
                        Some(setting) => Request::SetSetting { setting: setting.clone(), by: Some(by) },
                        None => Request::UndoSetting,
                    };
                    let answer = service.handle(request).await.map(|response| match response {
                        Response::SettingSet(set) => Answer::Set(set),
                        Response::SettingUndone(undone) => Answer::Undone(undone.change),
                        other => panic!("not a settings answer: {other:?}"),
                    });
                    answered.push((step, by, answer));
                }
                answered
            })
        });
        let mut all = Vec::new();
        for task in tasks.collect::<Vec<_>>() {
            all.extend(task.await.unwrap());
        }
        all
    }

    /// Changes that don't restart the engine: the folder (gone or not), keeping awake, and limits
    /// in range or not.
    fn change() -> impl Strategy<Value = Setting> {
        let direction = prop_oneof![Just(Direction::Download), Just(Direction::Upload)];
        prop_oneof![
            any::<bool>().prop_map(|on| Setting::KeepAwake(Some(on))),
            Just(Setting::DefaultDestination(None)),
            Just(Setting::DefaultDestination(Some(proto::AbsolutePath::new("/no/such/folder").unwrap()))),
            (direction, proptest::option::of(prop_oneof![0..SpeedLimit::MIN, SpeedLimit::MIN..=SpeedLimit::MAX]))
                .prop_map(|(direction, bytes_per_sec)| Setting::SpeedLimit { direction, bytes_per_sec }),
            (prop_oneof![Just(proto::SeedingLimit::Ratio), Just(proto::SeedingLimit::Time)], proptest::option::of(0..2_000_000u64))
                .prop_map(|(at, value)| Setting::StopSeeding { at, value }),
        ]
    }

    cases::proptest! {
        #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

        /// What's saved is what's applied: a change refused (the service stopping, a value out of
        /// range) leaves `settings.json` as it was; one answered is saved, and its limits are the
        /// running engine's.
        #[test]
        fn a_change_is_saved_exactly_when_it_is_applied(changes in proptest::collection::vec(change(), 1..6), stopping in any::<bool>()) {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let dir = tempfile::tempdir().unwrap();
            rt.block_on(async {
                let running = if stopping {
                    None
                } else {
                    let engine = Engine::start(engine::Config {
                        data_dir: dir.path().to_owned(),
                        download_dir: dir.path().join("downloads"),
                        listen_port: 0,
                        upnp: false,
                        offline: true,
                        size_check_every: Duration::from_secs(5),
                        poll_every: engine::POLL_EVERY,
                        trash: engine::system_trash(),
                        speed_limits: Default::default(),
                        seeding: Default::default(),
                    })
                    .await
                    .unwrap();
                    let port = NonZeroU16::new(51413).unwrap();
                    Some(Arc::new(Running::new(engine, port, proto::ListenPort::Picked(port))))
                };
                let state = if stopping { State::Stopping } else { State::Idle { since: Instant::now() } };
                let service = service(dir.path(), state, running.clone());
                for change in changes {
                    let before = std::fs::read(dir.path().join("settings.json")).ok();
                    let answer = service.set(change.clone(), None).await;
                    let after = std::fs::read(dir.path().join("settings.json")).ok();
                    match &answer {
                        Err(_) => prop_assert_eq!(&after, &before, "refused, nothing saved: {:?}", change),
                        Ok(answered) => {
                            let saved = settings::load(dir.path()).unwrap().value;
                            prop_assert_eq!(saved.speed_limits, answered.settings.speed_limits, "saved what it answers");
                            let engine = &running.as_ref().expect("answered, so running").engine;
                            let applied = engine.limits();
                            let bps = |l: Option<SpeedLimit>| l.map(SpeedLimit::bytes_per_sec);
                            prop_assert_eq!((applied.download_bps, applied.upload_bps), (bps(saved.speed_limits.download), bps(saved.speed_limits.upload)), "and applied");
                            prop_assert_eq!(saved.seeding, answered.settings.seeding, "saved the seeding limits it answers");
                            prop_assert_eq!(engine.seeding().await, saved.seeding.into(), "and goes by them");
                        }
                    }
                    if stopping {
                        prop_assert!(matches!(answer, Err(Failure::Refused(Refusal::Stopping)) | Err(Failure::Refused(_))), "{:?}", change);
                    }
                }
                if let Some(running) = running {
                    drop(service);
                    Arc::into_inner(running).expect("the only holder").engine.stop().await;
                }
                Ok(())
            })?;
        }

        /// Settings changes and undos (#221), against a stack of what each change's setting was: a
        /// change that took effect is the newest, one refused or of the same value isn't one; an
        /// undo takes the newest back, saved and applied as a change is, and with none is refused;
        /// what's listed is the stack.
        #[test]
        fn an_undo_takes_back_the_newest_change_that_took_effect(steps in proptest::collection::vec(proptest::option::of(change()), 1..12)) {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let dir = tempfile::tempdir().unwrap();
            rt.block_on(async {
                let engine = Engine::start(engine::Config {
                    data_dir: dir.path().to_owned(),
                    download_dir: dir.path().join("downloads"),
                    listen_port: 0,
                    upnp: false,
                    offline: true,
                    size_check_every: Duration::from_secs(5),
                    poll_every: engine::POLL_EVERY,
                    trash: engine::system_trash(),
                    speed_limits: Default::default(),
                    seeding: Default::default(),
                })
                .await
                .unwrap();
                let port = NonZeroU16::new(51413).unwrap();
                let running = Arc::new(Running::new(engine, port, proto::ListenPort::Picked(port)));
                let service = service(dir.path(), State::Idle { since: Instant::now() }, Some(running.clone()));
                let mut stack: Vec<(SettingName, Settings)> = Vec::new();
                for step in steps {
                    let before = service.rules().settings;
                    match step {
                        Some(change) => {
                            let name = change.name();
                            if let Ok(set) = service.set(change, None).await {
                                let changed = restored(name, &before, &service.rules().settings) != before;
                                prop_assert_eq!(set.change.as_ref().map(|c| c.name), changed.then_some(name), "the answer names the change it made, if any");
                                if changed {
                                    let listed = service.rules().changes.listed();
                                    prop_assert_eq!(listed.last(), set.change.as_ref(), "the newest listed");
                                    stack.push((name, before));
                                }
                            }
                        }
                        None => match (service.undo_setting().await, stack.pop()) {
                            (Ok(undone), Some((name, was))) => {
                                prop_assert_eq!(undone.change.name, name, "the newest");
                                let now = service.rules().settings;
                                prop_assert_eq!(&now, &restored(name, &before, &was), "back as it was, the rest as it is");
                                prop_assert_eq!(&settings::load(dir.path()).unwrap().value, &now, "and saved");
                                prop_assert_eq!(running.engine.limits().download_bps, now.speed_limits.download.map(SpeedLimit::bytes_per_sec), "and applied");
                            }
                            (Err(Failure::Refused(Refusal::NothingToUndo)), None) => {}
                            (answer, expected) => prop_assert!(false, "{:?}, not {:?}", answer.map(|u| u.change), expected.map(|e| e.0)),
                        },
                    }
                    let listed: Vec<SettingName> = service.configured_now().unwrap().changes.iter().map(|c| c.name).collect();
                    prop_assert_eq!(listed, stack.iter().map(|(name, _)| *name).collect::<Vec<_>>(), "it lists the stack");
                }
                drop(service);
                Arc::into_inner(running).expect("the only holder").engine.stop().await;
                Ok(())
            })?;
        }

        /// Two clients changing settings at once, any setting, each answered: the actor takes them
        /// one at a time, so the result is the machine's over them in the order they were taken
        /// (each answer's `at`), the answers too, and none is lost. A refused one is refused
        /// whatever came before it.
        #[test]
        fn two_clients_changes_at_once_are_taken_one_at_a_time_none_lost(
            first in proptest::collection::vec(change(), 1..10),
            second in proptest::collection::vec(change(), 1..10),
        ) {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let dir = tempfile::tempdir().unwrap();
            rt.block_on(async {
                let (service, running) = with_engine(dir.path()).await;
                let start = service.rules();
                let answered = two_clients(&service, [first, second].map(|changes| changes.into_iter().map(Some).collect())).await;
                let mut taken: Vec<(u64, rules::Event, Option<proto::SettingChange>)> = Vec::new();
                for (setting, by, answer) in answered {
                    let event = rules::Event::Command(rules::Command::set(setting.unwrap(), Some(by), |folder| Destination::parse(folder.clone()).err()));
                    match answer {
                        Ok(Answer::Set(set)) => taken.push((set.at, event, set.change)),
                        Err(Failure::Refused(refusal)) => prop_assert_eq!(rules::decide(&start, &event).err(), Some(refusal), "refused whatever came first"),
                        other => prop_assert!(false, "{:?}", other.map(drop)),
                    }
                }
                taken.sort_by_key(|(at, ..)| *at);
                prop_assert!(taken.windows(2).all(|w| w[0].0 < w[1].0), "one at a time: each its own count");
                let mut state = start;
                for (_, event, change) in &taken {
                    let next = rules::decide(&state, event).expect("taken, so decided");
                    prop_assert_eq!(change, &next.made_since(&state), "answered as the machine decides it, in the order taken");
                    state = next;
                }
                prop_assert_eq!(&service.rules(), &state, "nothing lost");
                prop_assert_eq!(&settings::load(dir.path()).unwrap().value, &state.settings, "and saved");
                prop_assert_eq!(running.engine.limits().download_bps, state.settings.speed_limits.download.map(SpeedLimit::bytes_per_sec), "and applied");
                drop(service);
                Arc::into_inner(running).expect("the only holder").engine.stop().await;
                Ok(())
            })?;
        }

        /// Two clients changing and undoing at once: an undo takes the newest, whoever made it, so
        /// each change answered is undone at most once, by whichever undo took it, and what's
        /// listed at the end is every change made but those undone, oldest first.
        #[test]
        fn two_clients_undos_at_once_each_take_their_own_change(
            first in proptest::collection::vec(proptest::option::of(change()), 1..10),
            second in proptest::collection::vec(proptest::option::of(change()), 1..10),
        ) {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let dir = tempfile::tempdir().unwrap();
            rt.block_on(async {
                let (service, running) = with_engine(dir.path()).await;
                let answered = two_clients(&service, [first, second]).await;
                let (mut made, mut undone) = (Vec::new(), Vec::new());
                for (_, _, answer) in answered {
                    match answer {
                        Ok(Answer::Set(set)) => made.extend(set.change),
                        Ok(Answer::Undone(change)) => undone.push(change),
                        Err(Failure::Refused(_)) => {}
                        other => prop_assert!(false, "{:?}", other.map(drop)),
                    }
                }
                made.sort_by_key(|c| c.seq);
                for change in &undone {
                    prop_assert!(made.contains(change), "{:?} undone, never made", change);
                    prop_assert_eq!(undone.iter().filter(|c| *c == change).count(), 1, "undone once");
                }
                let left: Vec<_> = made.into_iter().filter(|c| !undone.contains(c)).collect();
                prop_assert_eq!(service.rules().changes.listed(), left, "what's listed is what's left");
                drop(service);
                Arc::into_inner(running).expect("the only holder").engine.stop().await;
                Ok(())
            })?;
        }

        /// The service's settings are the machine's (`settings_changes`), as the GUI's fake's
        /// are (`gui/src/service/memory/settings_tests.rs`), so the two can't disagree: over
        /// generated changes and undos, what it answers and keeps is what the machine decides from
        /// what it kept before.
        #[test]
        fn the_services_settings_are_the_machines(steps in proptest::collection::vec(proptest::option::of(change()), 1..12)) {
            let rt = tokio::runtime::Runtime::new().unwrap();
            let dir = tempfile::tempdir().unwrap();
            rt.block_on(async {
                let engine = Engine::start(engine::Config {
                    data_dir: dir.path().to_owned(),
                    download_dir: dir.path().join("downloads"),
                    listen_port: 0,
                    upnp: false,
                    offline: true,
                    size_check_every: Duration::from_secs(5),
                    poll_every: engine::POLL_EVERY,
                    trash: engine::system_trash(),
                    speed_limits: Default::default(),
                    seeding: Default::default(),
                })
                .await
                .unwrap();
                let port = NonZeroU16::new(51413).unwrap();
                let running = Arc::new(Running::new(engine, port, proto::ListenPort::Picked(port)));
                let service = service(dir.path(), State::Idle { since: Instant::now() }, Some(running.clone()));
                for step in steps {
                    let before = service.rules();
                    let (event, answer) = match step {
                        Some(setting) => {
                            let set = rules::Command::set(setting.clone(), Some(5), |folder| Destination::parse(folder.clone()).err());
                            (set, service.set(setting, Some(5)).await.map(|set| set.change))
                        }
                        None => (rules::Command::Undo, service.undo_setting().await.map(|undone| Some(undone.change))),
                    };
                    let decided = rules::decide(&before, &rules::Event::Command(event.clone()));
                    match (answer, decided) {
                        (Err(Failure::Refused(refusal)), Err(decided)) => prop_assert_eq!(refusal, decided),
                        (Ok(change), Ok(decided)) => {
                            prop_assert_eq!(&service.rules(), &decided, "kept as decided");
                            let made = match event {
                                rules::Command::Undo => before.changes.newest().cloned(),
                                rules::Command::Set { .. } => decided.made_since(&before),
                            };
                            prop_assert_eq!(change, made, "the change it answers is the one decided");
                            prop_assert_eq!(&settings::load(dir.path()).unwrap().value, &decided.settings, "and saved");
                        }
                        (answer, decided) => prop_assert!(false, "answered {:?}, decided {:?}", answer.map(drop), decided.map(drop)),
                    }
                }
                drop(service);
                Arc::into_inner(running).expect("the only holder").engine.stop().await;
                Ok(())
            })?;
        }
    }
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    /// `main`'s stop of the engine is watched: an engine whose actor is held as its stop begins, in
    /// a call that never returns (as a read waiting on a privacy prompt held it), makes no progress,
    /// so once the deadline passes the service removes its socket and exits, the engine still held.
    /// The watchdog's looks, exactly: each look without progress counts toward its warning and its
    /// exit, and one that sees progress starts the count again. The looks run on its own thread,
    /// each bumping the counter first or not, as scripted.
    #[test]
    fn the_watchdog_exits_after_exactly_its_looks_without_progress_and_progress_resets_them() {
        let patience = Patience { warn_after: 2, exit_after: 4 };
        assert_eq!(
            (1..=5).map(|n| patience.verdict(n)).collect::<Vec<_>>(),
            [Verdict::Waits, Verdict::Warns, Verdict::Waits, Verdict::Exits, Verdict::Exits]
        );
        let progress = engine::Progress::default();
        // Three looks of nothing, then progress, then looks of nothing until it exits.
        let script = [false, false, false, true, false, false, false, false, false];
        let looked = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (exits, exited) = std::sync::mpsc::channel();
        let look = {
            let (progress, looked) = (progress.clone(), looked.clone());
            move |_: &std::sync::mpsc::Receiver<()>| {
                let n = looked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if script[n] {
                    progress.made();
                }
                true
            }
        };
        let _watched = watch_stop(progress, patience, look, move || exits.send(()).unwrap());
        exited.recv_timeout(Duration::from_secs(5)).expect("exited");
        assert_eq!(looked.load(std::sync::atomic::Ordering::SeqCst), 8, "3 still, 1 reset, then 4 still");
    }

    /// A watch dropped (the stop over) just as its deadline passes doesn't exit.
    #[test]
    fn a_watchdog_whose_stop_ended_does_not_exit() {
        let slot = Arc::new(std::sync::Mutex::new(None::<Watched>));
        let (go, goes) = std::sync::mpsc::channel::<()>();
        let (looked, looks) = std::sync::mpsc::channel::<()>();
        let (exits, exited) = std::sync::mpsc::channel::<()>();
        let look = {
            let slot = slot.clone();
            let mut once = true;
            move |_: &std::sync::mpsc::Receiver<()>| {
                goes.recv().unwrap();
                // The stop ends during this look, just before its verdict.
                drop(slot.lock().unwrap().take());
                std::mem::take(&mut once).then(|| looked.send(()).unwrap()).is_some()
            }
        };
        let watched =
            watch_stop(engine::Progress::default(), Patience { warn_after: 1, exit_after: 1 }, look, move || exits.send(()).unwrap());
        *slot.lock().unwrap() = Some(watched);
        go.send(()).unwrap();
        looks.recv_timeout(Duration::from_secs(5)).expect("looked");
        assert!(exited.recv_timeout(Duration::from_millis(500)).is_err(), "it didn't exit");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stop_held_in_a_call_that_never_returns_removes_the_socket_and_exits() {
        let dir = tempfile::tempdir().unwrap();
        let (service, running) = set_tests::with_engine(dir.path()).await;
        let gate = running.engine.stop_gate();
        let progress = running.engine.progress();
        gate.hold(true);
        let _opens = OnDrop({
            let gate = gate.clone();
            move || gate.hold(false)
        });
        drop(running);
        let socket = dir.path().join("service.sock");
        fs::write(&socket, b"").unwrap();
        let (look, looks) = looks_by_hand();
        let (exits, exited) = std::sync::mpsc::channel();
        let patience = Patience { warn_after: 1, exit_after: 3 };
        let stopping = tokio::spawn({
            let (service, socket) = (service.clone(), socket.clone());
            async move { service.stop_engine(&socket, patience, looks, move || exits.send(()).unwrap()).await }
        });
        for _ in 0..1000 {
            if gate.waiting() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(gate.waiting(), "the engine's actor is held");
        let answered = service.refused(true, Refusal::Stopping);
        assert!(
            matches!(answered, Response::Stopping { progress: p } if p == progress.so_far()),
            "a hello says its stop's progress: {answered:?}"
        );
        let mut looked = 0;
        while look.send(()).is_ok() {
            looked += 1;
            assert!(looked <= 10, "it never exits");
        }
        exited.recv_timeout(Duration::from_secs(5)).expect("exited");
        assert_eq!(looked, patience.exit_after, "after its looks without progress");
        assert!(!socket.exists(), "its socket removed first");
        assert!(gate.waiting(), "while the engine is still held");
        gate.hold(false);
        stopping.await.unwrap();
    }

    /// While the service stops, a hello is answered with how far the stop has got, as it rises,
    /// so a client that asked for the stop can tell one that goes on from one that's stuck (#625);
    /// any other request is refused as stopping.
    #[tokio::test]
    async fn a_hello_while_stopping_is_answered_with_how_far_the_stop_has_got() {
        let dir = tempfile::tempdir().unwrap();
        let service = set_tests::service(dir.path(), State::Stopping, None);
        let (ours, theirs) = UnixStream::pair().unwrap();
        let serving = tokio::spawn({
            let service = service.clone();
            async move { serve_requests(theirs, &service).await }
        });
        let (reader, mut writer) = ours.into_split();
        let mut lines = BufReader::new(reader).lines();
        let mut ask = async |request: Request| {
            send_request(&mut writer, &request).await;
            serde_json::from_str::<Response>(&lines.next_line().await.unwrap().expect("answered")).unwrap()
        };
        let progress = engine::Progress::default();
        assert!(matches!(ask(Request::Hello).await, Response::Stopping { progress: 0 }), "before the engine's stop begins");
        let _ = service.stop_progress.set(progress.clone());
        progress.made();
        progress.made();
        assert!(matches!(ask(Request::Hello).await, Response::Stopping { progress: 2 }));
        progress.made();
        assert!(matches!(ask(Request::Hello).await, Response::Stopping { progress: 3 }), "as it rises");
        assert!(matches!(ask(Request::Settings).await, Response::Refused(Refusal::Stopping)));
        drop(ask);
        drop(writer);
        serving.await.unwrap().unwrap();
    }

    async fn send_request(writer: &mut tokio::net::unix::OwnedWriteHalf, request: &Request) {
        let mut line = serde_json::to_vec(request).unwrap();
        line.push(b'\n');
        writer.write_all(&line).await.unwrap();
    }

    /// Runs its closure when the test ends, however it ends.
    struct OnDrop<F: FnMut()>(F);

    impl<F: FnMut()> Drop for OnDrop<F> {
        fn drop(&mut self) {
            (self.0)();
        }
    }
}
#[cfg(test)]
mod reach_tests {
    use proto::{AbsolutePath, Unavailable};

    use super::*;

    /// A service in `dir` with a running engine.
    async fn running_service(dir: &std::path::Path) -> Arc<Service> {
        let engine = Engine::start(engine::Config {
            data_dir: dir.to_owned(),
            download_dir: dir.join("downloads"),
            listen_port: 0,
            upnp: false,
            offline: true,
            size_check_every: Duration::from_secs(5),
            poll_every: Duration::from_millis(100),
            trash: engine::system_trash(),
            speed_limits: Default::default(),
            seeding: Default::default(),
        })
        .await
        .unwrap();
        let port = NonZeroU16::new(51413).unwrap();
        let running = Arc::new(Running::new(engine, port, proto::ListenPort::Picked(port)));
        set_tests::service(dir, State::Idle { since: Instant::now() }, Some(running))
    }

    async fn settings_of(service: &Arc<Service>) -> proto::Settings {
        match service.handle(Request::Settings).await.unwrap() {
            Response::Settings(settings) => settings,
            other => panic!("not settings: {other:?}"),
        }
    }

    /// The Settings request says why the default folder can't be reached, as the engine watching it
    /// last found (#209): the service tells the engine which folder it is as the setting changes,
    /// and the answer never reads the disk itself.
    #[tokio::test]
    async fn the_settings_answer_says_why_the_default_folder_cant_be_reached() {
        let dir = tempfile::tempdir().unwrap();
        let service = running_service(dir.path()).await;
        let folder = dir.path().join("films");
        std::fs::create_dir(&folder).unwrap();
        let path = AbsolutePath::new(&folder).unwrap();
        service.set(Setting::DefaultDestination(Some(path.clone())), None).await.unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let missing = Some(Unavailable::FolderMissing { path });
        for _ in 0..100 {
            if settings_of(&service).await.default_destination_unavailable == missing {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(settings_of(&service).await.default_destination_unavailable, missing, "removed, the answer says it's missing");
        service.set(Setting::DefaultDestination(None), None).await.unwrap();
        for _ in 0..100 {
            if settings_of(&service).await.default_destination_unavailable.is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(settings_of(&service).await.default_destination_unavailable, None, "none set, nothing to reach");
    }

    /// Right after the default folder changes, the answer is the new folder's: the old one's
    /// reason (it was unreachable, the new one is fine) is gone from it, not from the next
    /// snapshot (`phantom settings default-destination …` prints that answer).
    #[tokio::test]
    async fn the_answer_to_a_change_of_the_default_folder_isnt_the_old_folders() {
        let dir = tempfile::tempdir().unwrap();
        let service = running_service(dir.path()).await;
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let old_path = AbsolutePath::new(&old).unwrap();
        service.set(Setting::DefaultDestination(Some(old_path.clone())), None).await.unwrap();
        std::fs::remove_dir(&old).unwrap();
        let missing = Some(Unavailable::FolderMissing { path: old_path });
        for _ in 0..100 {
            if settings_of(&service).await.default_destination_unavailable == missing {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert_eq!(settings_of(&service).await.default_destination_unavailable, missing, "the old one is missing");
        let answered = service.set(Setting::DefaultDestination(Some(AbsolutePath::new(&new).unwrap())), None).await.unwrap();
        assert_eq!(answered.settings.default_destination_unavailable, None, "the answer is the new folder's");
    }
}
