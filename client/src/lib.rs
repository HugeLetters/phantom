//! Reaching the service from a client: [`Client`] connects (starting the service if needed),
//! checks the service is the build it would start and has one blocking method per request. Each answers
//! with a [`Failure`] when it fails: refused, with the reason, or an error. [`display`] renders what it returns for people, the service's typed reasons too.
//!
//! Connecting is a machine, [`connection`], shared by every client: the CLI runs it until it's connected or
//! lost ([`Client::connect_or_spawn`]); the app's connection thread runs it for as long as the app does,
//! through the same [`Socket`].

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use connection::{Build, Cant, Do, Lost, Observed, State, World};
use proto::files::{data_dir, socket_path};
use proto::{
    AbsolutePath, AddSource, Added, Details, Reach, Refusal, Request, Response, Setting, Settings, Snapshot, TorrentCommand, TorrentId,
    TorrentInfo,
};

pub mod connection;
pub mod display;
mod link;
#[cfg(unix)]
mod peer;
pub mod setting;
mod spawn;
#[cfg(all(test, unix))]
mod terminate_tests;
mod transport;
#[cfg(all(test, unix))]
mod words_tests;

use transport::Stream;

pub use link::{Link, add_source, magnet_link, parse_link};

/// Why the link field's text can't be added; [`display::torrents::link_problem`] words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkProblem {
    NotALink,
    /// A magnet link whose info hash is missing or not whole.
    NoInfoHash,
}

/// Why a request didn't do what it asks: the service refused it, for a reason a caller can act on
/// (e.g. ask for a destination), or it failed. Shown in [`display`]'s words.
#[derive(Debug)]
pub enum Failure {
    Refused(Refusal),
    /// The service failed it, for a reason of its own ([`display::service_error`] words it).
    Failed(proto::ServiceError),
    /// The connection to the service is lost, or was never made ([`display::connection::lost`] words it).
    Lost(Lost),
    /// A service of another build is still running: asked to stop, it didn't, and it wasn't told
    /// to quit, or couldn't be (`refused`, why). [`display::connection::stuck`] words it.
    Stuck {
        refused: Option<Cant>,
    },
    /// Something here: the connection, or an answer that can't be read.
    Error(anyhow::Error),
}

impl From<anyhow::Error> for Failure {
    fn from(error: anyhow::Error) -> Self {
        Self::Error(error)
    }
}

impl From<proto::Fault> for Failure {
    fn from(fault: proto::Fault) -> Self {
        match fault {
            proto::Fault::Refused { refusal } => Self::Refused(refusal),
            proto::Fault::Error { error } => Self::Failed(error),
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::Error(error.into())
    }
}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::Error(error.into())
    }
}

/// An error shows as the error itself, its causes too (`{:#}`, or through `source`).
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(refusal) => f.write_str(&display::torrents::refusal(refusal)),
            Self::Failed(error) => f.write_str(&display::service_error(error)),
            Self::Lost(why) => f.write_str(&display::connection::lost(why)),
            Self::Stuck { refused } => f.write_str(&display::connection::stuck(refused.as_ref())),
            Self::Error(e) => std::fmt::Display::fmt(e, f),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(_) | Self::Failed(_) | Self::Lost(_) | Self::Stuck { .. } => None,
            Self::Error(e) => e.source(),
        }
    }
}

/// `path` from the root: a relative one against the current directory, as the person giving it
/// means. The protocol only carries absolute paths.
pub fn absolute(path: &Path) -> Result<AbsolutePath> {
    let path = std::path::absolute(path).with_context(|| format!("can't resolve {}", path.display()))?;
    Ok(AbsolutePath::new(path).expect("std::path::absolute"))
}

/// `phantom-service` next to the running executable, where every client expects it.
pub fn sibling_service_exe() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name("phantom-service"))
}

/// Blocking client. Each open `Client` keeps the service alive.
pub struct Client {
    reader: BufReader<Stream>,
    writer: Stream,
    pub service_version: String,
}

impl Client {
    /// Connects to a running service. Fails if none is running or it isn't the sibling
    /// `phantom-service` build.
    pub fn connect() -> Result<Self> {
        Self::connect_to_build_of(&sibling_service_exe()?)
    }

    fn connect_to_build_of(service_exe: &Path) -> Result<Self> {
        let mut client = Self::connect_raw()?;
        let build_id = client.hello()?;
        let ours = our_build_id(service_exe)?;
        if build_id != ours {
            bail!("{}", display::connection::other_build(&build_id, ours));
        }
        Ok(client)
    }

    /// Connects to the service, starting `service_exe` if none is running. A service
    /// that isn't `service_exe`'s build, or is stopping, is waited for to go and replaced.
    pub fn connect_or_spawn(service_exe: &Path) -> Result<Self, Failure> {
        let mut socket = Socket::new(service_exe);
        match connection::settle(State::Connecting, &mut socket) {
            State::Lost { why, .. } => Err(Failure::Lost(why)),
            State::Outdated => Err(Failure::Lost(Lost::Outdated)),
            State::Stuck { refused } => Err(Failure::Stuck { refused }),
            State::Connected { .. } => Ok(socket.take().expect("connected through a hello")),
            State::Connecting | State::Replacing { .. } | State::Terminating { .. } | State::Spawning { .. } => {
                unreachable!("settle stops at Connected, Lost, Stuck or Outdated")
            }
        }
    }

    /// Another connection to the service the machine reached, as it is: no hello, no starting one.
    pub fn open() -> Result<Self> {
        Self::connect_raw()
    }

    fn connect_raw() -> Result<Self> {
        let stream = Stream::connect(socket_path())?;
        Ok(Self { reader: BufReader::new(stream.try_clone()?), writer: stream, service_version: String::new() })
    }

    /// The service's build id.
    fn hello(&mut self) -> Result<String> {
        match self.greet()? {
            Ok(build_id) => Ok(build_id),
            Err(progress) => bail!("the service is stopping (progress {progress})"),
        }
    }

    /// The service's build id, or how far its stop has got, when it's stopping and says so
    /// ([`Response::Stopping`]).
    fn greet(&mut self) -> Result<Result<String, u64>> {
        match self.call(&Request::Hello)? {
            Response::Hello { build_id, service_version } => {
                self.service_version = service_version;
                Ok(Ok(build_id))
            }
            Response::Stopping { progress } => Ok(Err(progress)),
            other => bail!("unexpected response: {other:?}"),
        }
    }

    /// The connection as a stream of snapshots, with the details of the torrents `watching`.
    pub fn subscribe(mut self, watching: Vec<TorrentId>) -> Result<Subscription, Failure> {
        self.send(&Request::Subscribe { watching })?;
        Ok(Subscription { client: self })
    }

    /// The latest snapshot, on this connection, which is then done: with the details of
    /// `watching`.
    pub fn snapshot(self, watching: Vec<TorrentId>) -> Result<Snapshot, Failure> {
        self.subscribe(watching)?.receive()
    }

    /// Every torrent now: the first snapshot's list, on this connection.
    pub fn list(&mut self) -> Result<Vec<TorrentInfo>, Failure> {
        Ok(self.snapshot_here(Vec::new())?.torrents)
    }

    /// The first snapshot on this connection, which becomes a stream: so the client goes on with a
    /// fresh one to the same service, opened first so the service never sees it without one.
    fn snapshot_here(&mut self, watching: Vec<TorrentId>) -> Result<Snapshot, Failure> {
        let fresh = Self { service_version: self.service_version.clone(), ..Self::connect_raw()? };
        std::mem::replace(self, fresh).snapshot(watching)
    }

    pub fn add(&mut self, source: AddSource, paused: bool, destination: Option<AbsolutePath>) -> Result<Added, Failure> {
        match self.call(&Request::Add { source, paused, destination })? {
            Response::Added(added) => Ok(added),
            other => Err(unexpected(other)),
        }
    }

    /// `command` for each of `ids` in one request (a Remove or a Delete of several is one undo
    /// step): those that didn't do as asked, with why.
    pub fn commands(&mut self, ids: &[TorrentId], command: TorrentCommand) -> Result<Vec<(TorrentId, Failure)>, Failure> {
        match self.call(&Request::Torrents { ids: ids.to_vec(), command })? {
            Response::Commanded { failed } => Ok(failed.into_iter().map(|f| (f.id, f.failure.into())).collect()),
            other => Err(unexpected(other)),
        }
    }

    /// `moves` into `to` in one request, a step each in the order given (they run one after another
    /// in it, #270), each with its own choice for a clash: those that didn't move, with why.
    pub fn moves(&mut self, to: AbsolutePath, moves: Vec<proto::MoveOf>) -> Result<Vec<(TorrentId, Failure)>, Failure> {
        match self.call(&Request::Moves { to, moves })? {
            Response::Commanded { failed } => Ok(failed.into_iter().map(|f| (f.id, f.failure.into())).collect()),
            other => Err(unexpected(other)),
        }
    }

    /// Which of `ids` a Move into `to` would find files of its own at already, in the order of `ids`.
    /// `names` are those some would take there ([`Request::Clashes`]).
    pub fn clashes(
        &mut self,
        ids: &[TorrentId],
        to: AbsolutePath,
        names: BTreeMap<TorrentId, proto::FileName>,
    ) -> Result<Vec<proto::Clashing>, Failure> {
        match self.call(&Request::Clashes { ids: ids.to_vec(), to, names })? {
            Response::Clashes { clashing } => Ok(clashing),
            other => Err(unexpected(other)),
        }
    }

    /// A name torrent `id` could take in `to`, with nothing at it there ([`Request::FreeName`]).
    pub fn free_name(&mut self, id: TorrentId, to: AbsolutePath) -> Result<proto::FileName, Failure> {
        match self.call(&Request::FreeName { id, to })? {
            Response::FreeName { name } => Ok(name),
            other => Err(unexpected(other)),
        }
    }

    /// Free paths for a Place of torrent `id`'s files `to`: the same, the clashing ones numbered
    /// ([`Request::FreePlaces`]).
    pub fn free_places(
        &mut self,
        id: TorrentId,
        to: BTreeMap<usize, proto::FilePath>,
    ) -> Result<BTreeMap<usize, proto::FilePath>, Failure> {
        match self.call(&Request::FreePlaces { id, to })? {
            Response::FreePlaces { to } => Ok(to),
            other => Err(unexpected(other)),
        }
    }

    /// A URL to stream file `file` of torrent `id` from, if it's one to stream now ([`Request::Stream`]).
    pub fn stream(&mut self, id: TorrentId, file: usize) -> Result<Option<proto::StreamUrl>, Failure> {
        match self.call(&Request::Stream { id, file })? {
            Response::Stream { url } => Ok(url),
            other => Err(unexpected(other)),
        }
    }

    /// `command` for torrent `id`.
    pub fn command(&mut self, id: TorrentId, command: TorrentCommand) -> Result<(), Failure> {
        match self.commands(&[id], command)?.into_iter().next() {
            Some((_, failure)) => Err(failure),
            None => Ok(()),
        }
    }

    /// Torrent `id`'s files now, from the first snapshot watching it: refused as a command for it
    /// is when it isn't in the list or has no info yet.
    pub fn details(&mut self, id: TorrentId) -> Result<Details, Failure> {
        let snapshot = self.snapshot_here(vec![id])?;
        snapshot.details_of(id).cloned().map_err(|why| Failure::Refused(Refusal::Torrent { id, why }))
    }

    /// Undoes the last Remove or Delete: what it undid.
    pub fn undo(&mut self) -> Result<proto::Undone, Failure> {
        match self.call(&Request::Undo)? {
            Response::Undone(undone) => Ok(undone),
            other => Err(unexpected(other)),
        }
    }

    pub fn settings(&mut self) -> Result<Settings, Failure> {
        match self.call(&Request::Settings)? {
            Response::Settings(settings) => Ok(settings),
            other => Err(unexpected(other)),
        }
    }

    /// Whether peers on the internet can connect ([`Request::Reach`]).
    pub fn reach(&mut self) -> Result<Reach, Failure> {
        match self.call(&Request::Reach)? {
            Response::Reach(reach) => Ok(reach),
            other => Err(unexpected(other)),
        }
    }

    pub fn set_setting(&mut self, setting: Setting) -> Result<Settings, Failure> {
        Ok(self.set_setting_by(setting, None)?.settings)
    }

    /// [`set_setting`](Self::set_setting), the change `by` this client's id for it, so it knows the
    /// change among the service's ([`proto::Configured::changes`]); the answer says which it is.
    pub fn set_setting_by(&mut self, setting: Setting, by: Option<u64>) -> Result<proto::SettingSet, Failure> {
        match self.call(&Request::SetSetting { setting, by })? {
            Response::SettingSet(set) => Ok(set),
            other => Err(unexpected(other)),
        }
    }

    /// Undoes the newest settings change, whoever made it: what it undid, and the settings now.
    pub fn undo_setting(&mut self) -> Result<proto::SettingUndone, Failure> {
        match self.call(&Request::UndoSetting)? {
            Response::SettingUndone(undone) => Ok(undone),
            other => Err(unexpected(other)),
        }
    }

    /// Stops the service regardless of other connected clients.
    pub fn shutdown(&mut self) -> Result<()> {
        self.send(&Request::Shutdown)
    }

    /// Blocks until the service closes the connection.
    pub fn wait_closed(&mut self) -> Result<()> {
        let mut buf = String::new();
        while self.reader.read_line(&mut buf)? > 0 {
            buf.clear();
        }
        Ok(())
    }

    fn call(&mut self, req: &Request) -> Result<Response, Failure> {
        self.send(req)?;
        self.receive()
    }

    /// The next line the service sends.
    fn receive(&mut self) -> Result<Response, Failure> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(anyhow!("service closed the connection").into());
        }
        match serde_json::from_str(&line)? {
            Response::Refused(refusal) => Err(Failure::Refused(refusal)),
            Response::Error { error } => Err(Failure::Failed(error)),
            resp => Ok(resp),
        }
    }

    fn send(&mut self, req: &Request) -> Result<()> {
        let mut line = serde_json::to_vec(req)?;
        line.push(b'\n');
        self.writer.write_all(&line)?;
        Ok(())
    }
}

/// A connection the service pushes [`Snapshot`]s on: blocks for the next; another thread can
/// change what it watches through [`watcher`](Self::watcher). Closing it ends the stream.
pub struct Subscription {
    client: Client,
}

impl Subscription {
    /// The next snapshot: the first at once, then one per change. Refused as stopping when the
    /// service stops.
    pub fn receive(&mut self) -> Result<Snapshot, Failure> {
        match self.client.receive()? {
            Response::Snapshot(snapshot) => Ok(snapshot),
            other => Err(unexpected(other)),
        }
    }

    /// How long [`receive`](Self::receive) waits before it fails; `None`: for as long as it takes.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<()> {
        Ok(self.client.reader.get_ref().set_read_timeout(timeout)?)
    }

    /// A handle to watch other torrents from another thread: the next snapshot has their details.
    pub fn watcher(&self) -> Result<Watcher> {
        Ok(Watcher(self.client.writer.try_clone()?))
    }
}

/// Changes what a [`Subscription`] watches.
pub struct Watcher(Stream);

impl Watcher {
    pub fn watch(&mut self, watching: Vec<TorrentId>) -> Result<()> {
        let mut line = serde_json::to_vec(&Request::Subscribe { watching })?;
        line.push(b'\n');
        Ok(self.0.write_all(&line)?)
    }

    /// Ends the stream: its reader sees the connection close.
    pub fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// The id of the service executable we'd start, read once per process (every client starts the
/// same one).
fn our_build_id(service_exe: &Path) -> Result<&'static str, Cant> {
    static ID: OnceLock<String> = OnceLock::new();
    if let Some(id) = ID.get() {
        return Ok(id);
    }
    let id = proto::files::exe_id(service_exe).map_err(|e| Cant::Read { path: service_exe.to_owned(), error: e.into() })?;
    Ok(ID.get_or_init(|| id))
}

fn spawn_service(service_exe: &Path) -> Result<(), Cant> {
    let data_dir_error = |e: std::io::Error| Cant::DataDir(e.into());
    std::fs::create_dir_all(data_dir()).map_err(data_dir_error)?;
    let log = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("service.log")).map_err(data_dir_error)?;
    spawn::service(service_exe, log).map_err(|e| Cant::Spawn { exe: service_exe.to_owned(), error: e.into() })
}

/// The socket and the real clock, which a connection reaches the service through.
pub struct Socket {
    service_exe: PathBuf,
    /// The connection that answered the last hello.
    client: Option<Client>,
}

impl Socket {
    /// For a connection that starts `service_exe`.
    pub fn new(service_exe: &Path) -> Self {
        Self { service_exe: service_exe.to_owned(), client: None }
    }

    /// The connection a hello from our build came through, once connected.
    pub fn take(&mut self) -> Option<Client> {
        self.client.take()
    }

    fn hello(&mut self) -> Observed {
        self.client = None;
        let ours = match our_build_id(&self.service_exe) {
            Ok(ours) => ours,
            Err(cant) => return Observed::Failed(cant),
        };
        let Ok(mut client) = Client::connect_raw() else {
            return held();
        };
        // One that accepts but never answers is as good as going.
        let _ = client.reader.get_ref().set_read_timeout(Some(HELLO_WITHIN));
        let hello = client.greet();
        let _ = client.reader.get_ref().set_read_timeout(None);
        match hello {
            Ok(Ok(build_id)) => {
                self.client = Some(client);
                if build_id == ours { Observed::Hello { build: Build::Ours } } else { self.which(&build_id, ours) }
            }
            Ok(Err(progress)) => Observed::Going { progress: Some(progress) },
            // Refused as stopping (a build before #625), or closed unanswered: on its way out.
            Err(_) => Observed::Going { progress: None },
        }
    }
}

impl Socket {
    /// Tells the service on the socket to quit (SIGTERM), unless it answers as ours or as the
    /// build installed since: one of ours may have started since the last look. Told when it
    /// answers as another build, refuses (stopping) or doesn't answer in time.
    fn terminate(&mut self) -> Observed {
        self.terminate_target(peer::Target::of)
    }

    /// [`terminate`](Self::terminate), whom to tell found by `target_of`.
    fn terminate_target(&mut self, target_of: impl FnOnce(&Stream) -> Result<peer::Target, peer::Error>) -> Observed {
        self.client = None;
        let ours = match our_build_id(&self.service_exe) {
            Ok(ours) => ours,
            Err(cant) => return Observed::Failed(cant),
        };
        let Ok(mut client) = Client::connect_raw() else {
            // Nothing on the socket to tell: as a hello finds it.
            return held();
        };
        // Whom to tell, fixed before anything is said on the connection. A failure waits: the
        // hello may show there's nobody to tell (one of ours, or the build installed since).
        let target = target_of(&client.writer);
        let _ = client.reader.get_ref().set_read_timeout(Some(HELLO_WITHIN));
        let hello = client.hello();
        let _ = client.reader.get_ref().set_read_timeout(None);
        if let Ok(build_id) = hello {
            if build_id == ours {
                self.client = Some(client);
                return Observed::Hello { build: Build::Ours };
            }
            match self.which(&build_id, ours) {
                Observed::Hello { build: Build::Other } => {}
                // A build being installed: looked at again, which finds it settled or Lost.
                Observed::Failed(_) => return Observed::Going { progress: None },
                seen => {
                    self.client = Some(client);
                    return seen;
                }
            }
        }
        drop(client);
        match target.and_then(peer::Target::terminate) {
            Ok(()) => Observed::Signalled,
            // Gone since: as a hello finds it.
            Err(peer::Error::Gone) => held(),
            Err(peer::Error::Refused(refusal)) => Observed::Failed(Cant::Tell(refusal)),
        }
    }

    /// A hello's `build_id` that isn't `ours`, against the `phantom-service` next to the client
    /// now. It's only another build while that's still ours: one being installed (missing,
    /// half-written) or replaced twice isn't a reason to shut a service down.
    fn which(&self, build_id: &str, ours: &str) -> Observed {
        match proto::files::exe_id(&self.service_exe) {
            Ok(now) if now == build_id => Observed::Hello { build: Build::Updated },
            Ok(now) if now == ours => Observed::Hello { build: Build::Other },
            Ok(_) => Observed::Failed(Cant::Changing(self.service_exe.clone())),
            Err(e) => Observed::Failed(Cant::Read { path: self.service_exe.clone(), error: e.into() }),
        }
    }
}

impl World for Socket {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn run(&mut self, act: &Do) -> Observed {
        match act {
            Do::Hello => self.hello(),
            Do::Shutdown => {
                if let Some(mut client) = self.client.take() {
                    // However it ends, the connection looks again.
                    let _ = client.reader.get_ref().set_read_timeout(Some(connection::REPLACE_WITHIN));
                    let _ = client.shutdown().and_then(|()| client.wait_closed());
                }
                Observed::Closed
            }
            Do::Terminate => self.terminate(),
            Do::Spawn => match spawn_service(&self.service_exe) {
                Ok(()) => Observed::Spawned,
                Err(cant) => Observed::Failed(cant),
            },
            Do::Wait(until) => {
                std::thread::sleep(until.saturating_duration_since(Instant::now()));
                Observed::Tick
            }
        }
    }

    /// Keeps the connection a hello came through only while the next step uses it: connected, the
    /// client takes it ([`Socket::take`]); a service of another build is asked to stop on it
    /// ([`Do::Shutdown`]). Any other is dropped, not kept open.
    fn observed(&mut self, state: &State) {
        if !matches!(state, State::Connected { .. }) && connection::next(state, Instant::now()) != Some(Do::Shutdown) {
            self.client = None;
        }
    }
}

/// Off Unix there's no process on a socket to tell: a Terminate fails, saying so.
#[cfg(not(unix))]
mod peer {
    use crate::connection::TellRefusal;

    pub struct Target;

    #[derive(Debug)]
    pub enum Error {
        #[allow(dead_code, reason = "the Unix peer's arm, matched alike; nothing here to be gone")]
        Gone,
        Refused(TellRefusal),
    }

    impl Target {
        pub fn of<S>(_: &S) -> Result<Self, Error> {
            Err(Error::Refused(TellRefusal::Unsupported))
        }

        pub fn terminate(self) -> Result<(), Error> {
            Err(Error::Refused(TellRefusal::Unsupported))
        }
    }
}

/// How long a service has to answer a connection's hello.
const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// With nothing on the socket: Going while a service still holds the data dir, else Gone.
fn held() -> Observed {
    match data_dir_held() {
        Ok(true) => Observed::Going { progress: None },
        Ok(false) => Observed::Gone,
        Err(e) => Observed::Failed(Cant::Read { path: proto::files::lock_path(), error: e.into() }),
    }
}

/// Whether a service holds the data dir's lock: starting, serving or stopping.
fn data_dir_held() -> std::io::Result<bool> {
    let lock = match File::open(proto::files::lock_path()) {
        Ok(lock) => lock,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match lock.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

/// An answer that isn't the one the request has.
fn unexpected(response: Response) -> Failure {
    anyhow!("unexpected response: {response:?}").into()
}
