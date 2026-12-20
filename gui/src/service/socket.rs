//! The real service, over its Unix socket.
//!
//! One connection thread owns the connection: it runs `client`'s [`connection`] (connecting, replacing a
//! service from another build or one that's stopping, starting one), and once connected
//! subscribes on the long-lived connection that keeps the service running while the app is open
//! (window closed or not). A reader thread forwards each snapshot the service pushes, with the
//! details of the torrents the app watches; the stream ending is how the thread learns the service
//! went. Nothing polls, and nothing else connects, starts or replaces a service.
//!
//! A command is a message to the thread with its completion ([ADR 0007]): held until connected
//! (also while a service that stopped or crashed is restarted), failed while lost or outdated.
//! Once connected the thread opens it a connection of its own, on its own thread, so a .torrent URL
//! that takes a while to download never blocks pausing or the list; the thread queues the
//! command's completion, with the result, after a snapshot it takes on that connection, so the
//! answer's effect shows first (the app keeps the later of two snapshots).
//! Threads queue [`Incoming`]s and call `wake` so the app drains them.
//!
//! [ADR 0007]: ../../../../docs/adr/0007-commands-answer-their-caller.md

use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use client::connection::{self, Command, Do, Event, Lost, Observed, Requests, State, Verdict, World};
use client::{Client, Failure, Socket, Watcher};
use proto::{AbsolutePath, AddSource, Added, Refusal, Setting, Settings, TorrentCommand, TorrentId};

use super::{AddError, AddRequest, Done, Incoming, Live, Service, answer};
use crate::model::Phantom;
use rune::Tx;

pub struct SocketService {
    shared: Arc<Shared>,
    thread: Sender<ToThread>,
}

/// A command, given the connection the thread opened for it, or why there's none.
type Job = Box<dyn FnOnce(Result<Client, Failure>) + Send>;

/// What the thread hears.
enum ToThread {
    Job(Job),
    /// The person tries again.
    Retry,
    /// The `n`-th subscription's stream ended, as this says.
    Ended {
        n: u64,
        what: Observed,
    },
}

struct Shared {
    incoming: Mutex<Vec<Incoming>>,
    /// The torrents whose details the snapshots carry.
    watching: Mutex<Vec<TorrentId>>,
    /// Changes what the subscription watches, while there is one.
    watcher: Mutex<Option<Watcher>>,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn push(&self, incoming: Incoming) {
        self.incoming.lock().unwrap().push(incoming);
        (self.wake)();
    }

    fn live(&self, live: Live) {
        self.push(Incoming::Live(live));
    }
}

impl SocketService {
    /// Starts the connection thread, which starts the service if none is running.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::spawn(wake, |_| ConnectionThread::new(State::Connecting, socket()))
    }

    /// As [`start`](Self::start), but connects and takes the first snapshot before returning, for
    /// headless runs whose virtual clock would otherwise draw before the list arrives.
    pub fn start_loaded(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::spawn(wake, |shared| {
            let mut owner = ConnectionThread::new(State::Connecting, socket());
            owner.state = connection::settle(State::Connecting, &mut owner.socket);
            show(&mut owner.shown, shared, &owner.state);
            if let Ok(snapshot) = Client::open().and_then(|c| Ok(c.snapshot(Vec::new())?)) {
                shared.live(Live::Snapshot(snapshot));
            }
            owner
        })
    }

    fn spawn(wake: impl Fn() + Send + Sync + 'static, owner: impl FnOnce(&Shared) -> ConnectionThread) -> Self {
        let shared =
            Arc::new(Shared { incoming: Mutex::default(), watching: Mutex::default(), watcher: Mutex::default(), wake: Box::new(wake) });
        let (to_thread, heard) = mpsc::channel();
        let mut owner = owner(&shared);
        let on_thread = shared.clone();
        let ended = to_thread.clone();
        thread::spawn(move || owner.run(&on_thread, &heard, &ended));
        Self { shared, thread: to_thread }
    }

    /// Runs `op` on a connection of its own, then takes a snapshot on it so its effect shows at
    /// once: queues the snapshot, then `done` with its result.
    fn run<T: Send + 'static>(&self, op: impl FnOnce(&mut Client) -> Result<T, Failure> + Send + 'static, done: Done<Result<T, Failure>>) {
        let shared = self.shared.clone();
        let job: Job = Box::new(move |connection| {
            let ran = connection.and_then(|mut c| {
                let result = op(&mut c)?;
                let watching = shared.watching.lock().unwrap().clone();
                Ok((result, c.subscribe(watching)?.receive()?))
            });
            match ran {
                Ok((result, snapshot)) => {
                    shared.live(Live::Snapshot(snapshot));
                    shared.push(answer(done, Ok(result)));
                }
                Err(e) => shared.push(answer(done, Err(e))),
            }
        });
        // The thread only ends with the app.
        let _ = self.thread.send(ToThread::Job(job));
    }
}

impl Service for SocketService {
    /// The first refused for want of a destination answers for the rest too, unsent: they'd be
    /// refused as well. Failing to reach the service fails the add as a whole: one failure.
    fn add(&mut self, sources: Vec<AddRequest>, destination: Option<AbsolutePath>, done: Done<Vec<Result<Added, AddError>>>) {
        let op = move |c: &mut Client| {
            let mut results = Vec::new();
            let mut sources = sources.into_iter();
            while let Some(source) = sources.next() {
                match add(c, &source, destination.clone()) {
                    Ok(added) => results.push(Ok(added)),
                    Err(Failure::Refused(Refusal::NoDestination)) => {
                        results.extend([source].into_iter().chain(sources).map(|s| Err(AddError::NoDestination(s))));
                        break;
                    }
                    Err(e) => results.push(Err(AddError::Failed(e))),
                }
            }
            Ok(results)
        };
        self.run(op, Box::new(move |s, ran, tx| done(s, ran.unwrap_or_else(|e| vec![Err(AddError::Failed(e))]), tx)));
    }

    fn command(&mut self, ids: &[TorrentId], command: TorrentCommand, done: Done<Vec<(TorrentId, Failure)>>) {
        let (ids, all) = (ids.to_vec(), ids.to_vec());
        // One request for all of them (#235). The snapshot after it has the files' new priorities
        // too, as it watches them.
        let each = move |c: &mut Client| -> Result<Vec<(TorrentId, Failure)>, Failure> { c.commands(&ids, command) };
        self.run(
            each,
            Box::new(move |s: &mut Phantom, result: Result<Vec<(TorrentId, Failure)>, Failure>, tx: &mut Tx| {
                // Not reaching the service: every one failed alike.
                let failed = result.unwrap_or_else(|e| all.iter().map(|&id| (id, Failure::Error(anyhow!("{e:#}")))).collect());
                done(s, failed, tx)
            }),
        );
    }

    fn moves(&mut self, to: AbsolutePath, moves: Vec<proto::MoveOf>, done: Done<Vec<(TorrentId, Failure)>>) {
        let all: Vec<TorrentId> = moves.iter().map(|m| m.id).collect();
        self.run(
            move |c| c.moves(to, moves),
            Box::new(move |s: &mut Phantom, result: Result<Vec<(TorrentId, Failure)>, Failure>, tx: &mut Tx| {
                // Not reaching the service: every one failed alike.
                let failed = result.unwrap_or_else(|e| all.iter().map(|&id| (id, Failure::Error(anyhow!("{e:#}")))).collect());
                done(s, failed, tx)
            }),
        );
    }

    fn clashes(
        &mut self,
        ids: Vec<TorrentId>,
        to: AbsolutePath,
        names: BTreeMap<TorrentId, proto::FileName>,
        done: Done<Result<Vec<proto::Clashing>, Failure>>,
    ) {
        self.run(move |c| c.clashes(&ids, to, names), done);
    }

    fn free_name(&mut self, id: TorrentId, to: AbsolutePath, done: Done<Result<proto::FileName, Failure>>) {
        self.run(move |c| c.free_name(id, to), done);
    }

    fn free_places(
        &mut self,
        id: TorrentId,
        to: BTreeMap<usize, proto::FilePath>,
        done: Done<Result<BTreeMap<usize, proto::FilePath>, Failure>>,
    ) {
        self.run(move |c| c.free_places(id, to), done);
    }

    fn folders(&mut self, id: TorrentId, done: Done<Result<Vec<proto::FolderOnDisk>, Failure>>) {
        self.run(move |c| c.folders(id), done);
    }

    fn stream(&mut self, id: TorrentId, file: usize, done: Done<Result<Option<proto::StreamUrl>, Failure>>) {
        self.run(move |c| c.stream(id, file), done);
    }

    fn undo(&mut self, done: Done<Result<proto::Undone, Failure>>) {
        self.run(|c| c.undo(), done);
    }

    fn settings(&mut self, done: Done<Result<Settings, Failure>>) {
        self.run(|c| c.settings(), done);
    }

    fn set_setting(&mut self, setting: Setting, by: Option<u64>, done: Done<Result<proto::SettingSet, Failure>>) {
        self.run(move |c| c.set_setting_by(setting, by), done);
    }

    fn undo_setting(&mut self, done: Done<Result<proto::SettingUndone, Failure>>) {
        self.run(|c| c.undo_setting(), done);
    }

    /// The service answers with a snapshot at once. A failure is the subscription's, which then
    /// ends; the next one watches these.
    fn watch_details(&mut self, ids: Vec<TorrentId>) {
        let mut watching = self.shared.watching.lock().unwrap();
        *watching = ids.clone();
        if let Some(watcher) = &mut *self.shared.watcher.lock().unwrap() {
            let _ = watcher.watch(ids);
        }
    }

    fn retry(&mut self) {
        // The thread only ends with the app.
        let _ = self.thread.send(ToThread::Retry);
    }

    fn poll(&mut self, _now: f64) -> Vec<Incoming> {
        std::mem::take(&mut *self.shared.incoming.lock().unwrap())
    }

    fn next_wake(&self) -> Option<Duration> {
        None
    }
}

fn socket() -> Socket {
    // Without our own executable's folder there's no service to start: every Spawn fails, saying so.
    Socket::new(&client::sibling_service_exe().unwrap_or_default())
}

fn add(c: &mut Client, request: &AddRequest, destination: Option<AbsolutePath>) -> Result<Added, Failure> {
    let source = match request {
        AddRequest::Link { source, .. } => source.clone(),
        AddRequest::File(path) => AddSource::TorrentFile(std::fs::read(path).with_context(|| format!("can't read {}", path.display()))?),
    };
    c.add(source, false, destination)
}

/// The connection thread's own: the machine's state and the socket it runs through, whose connection,
/// once connected, keeps the service running until the thread subscribes on it.
struct ConnectionThread {
    state: State,
    socket: Socket,
    /// Its connection is the subscription numbered this, whose reader thread tells when it ends.
    subscribed: Option<u64>,
    /// Subscriptions so far.
    subscriptions: u64,
    /// Commands that came before the thread connected: the machine says what becomes of each.
    requests: Requests<Job>,
    /// The state the app was last told.
    shown: Option<State>,
}

impl ConnectionThread {
    fn new(state: State, socket: Socket) -> Self {
        Self { state, socket, subscribed: None, subscriptions: 0, requests: Requests::default(), shown: None }
    }

    /// Runs the thread until the app ends: turns of the machine, and once connected the
    /// subscription and commands as they come.
    fn run(&mut self, shared: &Arc<Shared>, heard: &Receiver<ToThread>, ended: &Sender<ToThread>) {
        loop {
            show(&mut self.shown, shared, &self.state);
            if matches!(self.state, State::Connected { .. })
                && let Some(what) = self.subscribe(shared, ended)
            {
                self.turn(shared, &Event::Observed { what, at: Instant::now() });
                continue;
            }
            let held = self.requests.settle(&self.state);
            self.carry_out(held);
            let now = Instant::now();
            let received = match connection::next(&self.state, now) {
                Some(Do::Wait(until)) => heard.recv_timeout(until.saturating_duration_since(now)),
                // Connected, or stuck or outdated for good: waiting for what comes.
                None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
                // Due now (at the start, or a look whose time came): only the time has come.
                Some(_) => Err(RecvTimeoutError::Timeout),
            };
            let event = match received {
                Ok(ToThread::Job(job)) => {
                    let verdicts = self.requests.ask(&self.state, job);
                    self.carry_out(verdicts);
                    continue;
                }
                Ok(ToThread::Retry) => Event::Command(Command::Retry),
                // An older one's end, closed when the thread was no longer connected, is no news.
                Ok(ToThread::Ended { n, what }) if self.subscribed == Some(n) => {
                    self.subscribed = None;
                    Event::Observed { what, at: Instant::now() }
                }
                Ok(ToThread::Ended { .. }) => continue,
                Err(RecvTimeoutError::Timeout) => Event::Observed { what: Observed::Tick, at: Instant::now() },
                Err(RecvTimeoutError::Disconnected) => return,
            };
            self.turn(shared, &event);
        }
    }

    /// One turn of the machine on `event`, through the socket.
    fn turn(&mut self, shared: &Shared, event: &Event) {
        let mut world = Seen { socket: &mut self.socket, shared, shown: &mut self.shown, subscribed: &mut self.subscribed };
        self.state = connection::turn(&self.state, &mut world, event);
    }

    /// Does what the machine said of each request.
    fn carry_out(&self, verdicts: Vec<Verdict<Job>>) {
        for verdict in verdicts {
            match verdict {
                Verdict::Run(job) => start(job),
                Verdict::Refuse(job, why) => job(Err(lost(&why))),
            }
        }
    }

    /// Subscribes on the thread's connection, unless it has; a reader thread forwards the snapshots
    /// and tells the thread when the stream ends: the service going, or gone. `Closed` when the
    /// subscription can't be made.
    fn subscribe(&mut self, shared: &Arc<Shared>, ended: &Sender<ToThread>) -> Option<Observed> {
        if self.subscribed.is_some() {
            return None;
        }
        let connection = self.socket.take()?;
        // With what the app watches now (after a reconnect too), held until the watcher is in
        // place, so a change meanwhile isn't lost between the two.
        let watching = shared.watching.lock().unwrap();
        let Ok(mut snapshots) = connection.subscribe(watching.clone()) else { return Some(Observed::Closed) };
        *shared.watcher.lock().unwrap() = snapshots.watcher().ok();
        drop(watching);
        self.subscriptions += 1;
        let n = self.subscriptions;
        self.subscribed = Some(n);
        let (shared, ended) = (shared.clone(), ended.clone());
        thread::spawn(move || {
            let what = loop {
                match snapshots.receive() {
                    Ok(snapshot) => shared.live(Live::Snapshot(snapshot)),
                    Err(Failure::Refused(Refusal::Stopping)) => break Observed::Going { progress: None },
                    Err(_) => break Observed::Closed,
                }
            };
            let _ = ended.send(ToThread::Ended { n, what });
        });
        None
    }
}

/// The socket as the thread's turns go through it: each state decided is shown to the app at once
/// (a slow step, a hello or a Shutdown, shows what it's for meanwhile), and once no longer
/// connected, a subscription left ends and its end is no news.
struct Seen<'a> {
    socket: &'a mut Socket,
    shared: &'a Shared,
    shown: &'a mut Option<State>,
    subscribed: &'a mut Option<u64>,
}

impl World for Seen<'_> {
    fn now(&self) -> Instant {
        self.socket.now()
    }

    fn run(&mut self, act: &Do) -> Observed {
        self.socket.run(act)
    }

    fn observed(&mut self, state: &State) {
        self.socket.observed(state);
        if !matches!(state, State::Connected { .. }) {
            *self.subscribed = None;
            if let Some(watcher) = self.shared.watcher.lock().unwrap().take() {
                watcher.close();
            }
        }
        show(self.shown, self.shared, state);
    }
}

/// Tells the app `state`, when it isn't the one it was last told.
fn show(shown: &mut Option<State>, shared: &Shared, state: &State) {
    if shown.as_ref() != Some(state) {
        *shown = Some(state.clone());
        shared.live(Live::Connection(state.clone()));
    }
}

/// Runs a command on a connection the thread opens for it, on a thread of its own.
fn start(job: Job) {
    match Client::open() {
        Ok(connection) => drop(thread::spawn(move || job(Ok(connection)))),
        Err(e) => job(Err(e.into())),
    }
}

fn lost(why: &Lost) -> Failure {
    Failure::Lost(why.clone())
}

#[cfg(all(test, unix))]
mod tests;
