//! Reaching the service from a client: [`Client`] connects (starting the service if needed),
//! checks the service is the build it would start and has one blocking method per request. Each answers
//! with a [`Failure`] when it fails: refused, with the reason, or an error. [`display`] renders what it returns for people, the service's typed reasons too.
//!
//! Connecting is a [`machine`], shared by every client: the CLI runs it until it's connected or
//! lost ([`Client::connect_or_spawn`]); the app's link thread runs it for as long as the app does,
//! through the same [`Socket`].

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use machine::{Build, Do, Observed, State, World};
use proto::{
    AbsolutePath, AddSource, Added, Details, Refusal, Request, Response, Setting, Settings, Snapshot, Status, TorrentCommand, TorrentId,
    TorrentInfo, TorrentRefusal, data_dir, socket_path,
};

pub mod display;
mod link;
pub mod machine;
pub mod setting;
mod transport;

use transport::Stream;

pub use link::{Link, add_source, magnet_link, parse_link};

/// Why the link field's text can't be added; [`display::link_problem`] words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkProblem {
    NotALink,
    /// A magnet link whose info hash is missing or not whole.
    NoInfoHash,
}

/// Why something handed to the app from outside (a file opened from Finder, a link clicked in a
/// browser) isn't added; [`display::open_refusal`] words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenRefusal {
    NotOnDisk,
    NotATorrentFile,
    NotAMagnetLink,
}

/// Why a request didn't do what it asks: the service refused it, for a reason a caller can act on
/// (e.g. ask for a destination), or it failed. Shown in [`display`]'s words.
#[derive(Debug)]
pub enum Failure {
    Refused(Refusal),
    /// The service failed it, for a reason of its own ([`display::service_error`] words it).
    Failed(proto::ServiceError),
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
            Self::Refused(refusal) => f.write_str(&display::refusal(refusal)),
            Self::Failed(error) => f.write_str(&display::service_error(error)),
            Self::Error(e) => std::fmt::Display::fmt(e, f),
        }
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(_) | Self::Failed(_) => None,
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
            bail!("service is build {build_id}, we start {ours}");
        }
        Ok(client)
    }

    /// Connects to the service, starting `service_exe` if none is running. A service
    /// that isn't `service_exe`'s build, or is stopping, is waited for to go and replaced.
    pub fn connect_or_spawn(service_exe: &Path) -> Result<Self> {
        let mut socket = Socket::new(service_exe);
        match machine::settle(State::Connecting, &mut socket) {
            State::Lost { why, .. } => bail!("{}", display::lost(&why)),
            State::Outdated => bail!("{}", display::lost(&machine::Why::Outdated)),
            State::Stuck => bail!("{}", display::lost(&machine::Why::StillRunning)),
            _ => Ok(socket.take().expect("connected through a hello")),
        }
    }

    /// Another connection to the service a link reached, as it is: no hello, no starting one.
    pub fn open() -> Result<Self> {
        Self::connect_raw()
    }

    fn connect_raw() -> Result<Self> {
        let stream = Stream::connect(socket_path())?;
        Ok(Self { reader: BufReader::new(stream.try_clone()?), writer: stream, service_version: String::new() })
    }

    /// The service's build id.
    fn hello(&mut self) -> Result<String> {
        match self.call(&Request::Hello)? {
            Response::Hello { build_id, service_version } => {
                self.service_version = service_version;
                Ok(build_id)
            }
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
    pub fn clashes(&mut self, ids: &[TorrentId], to: AbsolutePath) -> Result<Vec<proto::Clashing>, Failure> {
        match self.call(&Request::Clashes { ids: ids.to_vec(), to })? {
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
        if let Some(details) = snapshot.details.into_iter().find(|d| d.id == id) {
            return Ok(details);
        }
        let why = match snapshot.torrents.iter().find(|t| t.id == id).map(|t| &t.status) {
            None => TorrentRefusal::NotInList,
            Some(Status::Error { failure: proto::TorrentFailure::FetchFailed { .. } }) => TorrentRefusal::FetchFailed,
            Some(_) => TorrentRefusal::NoInfoYet,
        };
        Err(Failure::Refused(Refusal::Torrent { id, why }))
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

/// The id of the service executable we'd start, hashed once per process (every client starts the
/// same one).
fn our_build_id(service_exe: &Path) -> Result<&'static str> {
    static ID: OnceLock<String> = OnceLock::new();
    if let Some(id) = ID.get() {
        return Ok(id);
    }
    let id = proto::exe_id(service_exe).with_context(|| format!("can't read {}", service_exe.display()))?;
    Ok(ID.get_or_init(|| id))
}

fn spawn_service(service_exe: &Path) -> Result<()> {
    std::fs::create_dir_all(data_dir())?;
    let log = std::fs::OpenOptions::new().create(true).append(true).open(data_dir().join("service.log"))?;
    let mut command = Command::new(service_exe);
    command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    // Own process group, so Ctrl+C in the client's terminal doesn't reach the service.
    transport::detached(&mut command).spawn().with_context(|| format!("failed to start {}", service_exe.display()))?;
    Ok(())
}

/// The socket and the real clock, which a link reaches the service through.
pub struct Socket {
    service_exe: PathBuf,
    /// The connection that answered the last hello.
    client: Option<Client>,
}

impl Socket {
    /// For a link that starts `service_exe`.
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
            Err(e) => return Observed::Failed(format!("{e:#}")),
        };
        let Ok(mut client) = Client::connect_raw() else {
            return held();
        };
        // One that accepts but never answers is as good as going.
        let _ = client.reader.get_ref().set_read_timeout(Some(HELLO_WITHIN));
        let hello = client.hello();
        let _ = client.reader.get_ref().set_read_timeout(None);
        match hello {
            Ok(build_id) => {
                self.client = Some(client);
                if build_id == ours { Observed::Hello { build: Build::Ours } } else { self.which(&build_id, ours) }
            }
            // Refused as stopping, or closed unanswered: on its way out.
            Err(_) => Observed::Going,
        }
    }
}

impl Socket {
    /// A hello's `build_id` that isn't `ours`, against the `phantom-service` next to the client
    /// now. It's only another build while that's still ours: one being installed (missing,
    /// half-written) or replaced twice isn't a reason to shut a service down.
    fn which(&self, build_id: &str, ours: &str) -> Observed {
        match proto::exe_id(&self.service_exe) {
            Ok(now) if now == build_id => Observed::Hello { build: Build::Updated },
            Ok(now) if now == ours => Observed::Hello { build: Build::Other },
            Ok(_) => Observed::Failed(format!("{} is changing", self.service_exe.display())),
            Err(e) => Observed::Failed(format!("can't read {}: {e}", self.service_exe.display())),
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
                    // However it ends, the link looks again.
                    let _ = client.reader.get_ref().set_read_timeout(Some(machine::REPLACE_WITHIN));
                    let _ = client.shutdown().and_then(|()| client.wait_closed());
                }
                Observed::Closed
            }
            Do::Terminate => match UnixStream::connect(socket_path()) {
                Ok(stream) => match terminate(&stream) {
                    Ok(()) => Observed::Signalled,
                    Err(e) => Observed::Failed(format!("{e:#}")),
                },
                // Nothing on the socket to tell: as a hello finds it.
                Err(_) => held(),
            },
            Do::Spawn => match spawn_service(&self.service_exe) {
                Ok(()) => Observed::Spawned,
                Err(e) => Observed::Failed(format!("{e:#}")),
            },
            Do::Wait(until) => {
                std::thread::sleep(until.saturating_duration_since(Instant::now()));
                Observed::Tick
            }
        }
    }
}

/// Tells the service on the data dir's socket to quit (SIGTERM): the process at the other end of
/// `stream`, a connection to it, once it's certain that's a `phantom-service` of this user.
fn terminate(stream: &UnixStream) -> Result<()> {
    let (pid, uid) = peer::of(stream)?;
    // SAFETY: getuid has no preconditions.
    if uid != unsafe { libc::getuid() } {
        bail!("the service's socket belongs to another user's process ({pid})");
    }
    let exe = peer::exe(pid)?;
    if exe.file_name() != Some("phantom-service".as_ref()) {
        bail!("the process on the service's socket ({pid}) is {}, not phantom-service", exe.display());
    }
    // SAFETY: kill has no memory preconditions; `pid` is a process checked just now.
    if unsafe { libc::kill(pid, libc::SIGTERM) } != 0 {
        return Err(std::io::Error::last_os_error()).with_context(|| format!("can't tell phantom-service ({pid}) to quit"));
    }
    Ok(())
}

/// The process at the other end of a Unix socket, and its executable.
mod peer {
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    use anyhow::{Context, Result};

    /// The peer's pid and user.
    #[cfg(target_os = "linux")]
    pub fn of(stream: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
        let mut cred = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: `cred` and `len` are valid for writing, and `len` is `cred`'s size.
        let got = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
        if got != 0 {
            return Err(std::io::Error::last_os_error()).context("can't tell which process the service is");
        }
        Ok((cred.pid, cred.uid))
    }

    #[cfg(target_os = "macos")]
    pub fn of(stream: &UnixStream) -> Result<(libc::pid_t, libc::uid_t)> {
        let fd = stream.as_raw_fd();
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        // SAFETY: `pid` and `len` are valid for writing, and `len` is `pid`'s size.
        let got = unsafe { libc::getsockopt(fd, libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
        let (mut uid, mut gid) = (0, 0);
        // SAFETY: `uid` and `gid` are valid for writing.
        if got != 0 || unsafe { libc::getpeereid(fd, &mut uid, &mut gid) } != 0 {
            return Err(std::io::Error::last_os_error()).context("can't tell which process the service is");
        }
        Ok((pid, uid))
    }

    /// The executable `pid` runs: on Linux one replaced on disk since it started still counts.
    #[cfg(target_os = "linux")]
    pub fn exe(pid: libc::pid_t) -> Result<PathBuf> {
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).with_context(|| format!("can't tell what process {pid} runs"))?;
        let exe = exe.to_string_lossy();
        Ok(PathBuf::from(exe.strip_suffix(" (deleted)").unwrap_or(&exe)))
    }

    #[cfg(target_os = "macos")]
    pub fn exe(pid: libc::pid_t) -> Result<PathBuf> {
        use std::os::unix::ffi::OsStrExt;
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: `buf` is valid for writing its whole length.
        let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        if len <= 0 {
            return Err(std::io::Error::last_os_error()).with_context(|| format!("can't tell what process {pid} runs"));
        }
        buf.truncate(len as usize);
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(&buf)))
    }
}

/// How long a service has to answer a link's hello.
const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// With nothing on the socket: Going while a service still holds the data dir, else Gone.
fn held() -> Observed {
    match data_dir_held() {
        Ok(true) => Observed::Going,
        Ok(false) => Observed::Gone,
        Err(e) => Observed::Failed(format!("can't read {}: {e}", proto::lock_path().display())),
    }
}

/// Whether a service holds the data dir's lock: starting, serving or stopping.
fn data_dir_held() -> std::io::Result<bool> {
    let lock = match File::open(proto::lock_path()) {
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
