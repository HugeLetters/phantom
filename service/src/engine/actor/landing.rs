//! Where the engine's background jobs land by a test's hand (#1097), so a generated case replays: their
//! results are parked as they come, not handled as the OS gets to them. [`Message::Land`] waits until
//! every job started is over or held at the test's gates, then hands the actor the first, in a fixed
//! order: by the kind of job, then by torrent; or the last, as the case says. With none left it ticks: a
//! poll of librqbit, then a size check, and the rounds saved if they're due. [`Message::Tick`] ticks before that. In a stop, where nobody asks, they're handled in the same order, once every one is over.
//!
//! Handled as ever: a client's commands, the tests' own looks, and what the disk probes find. Not covered:
//! what librqbit does by itself (its saves, its downloads, a torrent going live), a drive that doesn't
//! answer in time (the model tests wait for theirs however long it takes: #1298). A check's end and the
//! watcher's news aren't landed either: the next tick finds what they'd say.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use librqbit::TorrentStatsState;
use proto::TorrentId;
use tokio::sync::mpsc;

use super::{Actor, Message, came_to, files, work};

/// How many of the jobs under way and the checks the test holds, or never end: none is waited for.
pub(in crate::engine) type Held = Arc<dyn Fn(&Actor) -> usize + Send + Sync>;

pub(in crate::engine) struct Landing {
    pub(super) held: Held,
    /// In a lock only so the actor stays `Sync`: a test's message isn't.
    parked: Mutex<Vec<Message>>,
    skips: Skips,
}

impl Landing {
    pub(super) fn new(held: Held, skips: Skips) -> Self {
        Self { held, parked: Mutex::default(), skips }
    }
}

/// Why a size check found nothing, or the read of files set Off after one started none, landing by
/// hand: what the landing doesn't control, which can put a read a tick later in one replay (#1298).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::engine) enum Skipped {
    /// The drive didn't answer within `drives::PATIENCE`.
    Silent,
    /// librqbit had the torrent `Initializing`.
    Initializing,
    /// Its files were being granted, some still to come.
    Granting,
    /// Replace was trashing its files and making them again.
    Replacing,
    /// A Move of it went on instead.
    MoveGoesOn,
    /// No read of its files set Off: they were going to the Trash or moving.
    OnTheWay,
    /// No read of its files set Off: its destination was out of reach.
    Unavailable,
}

/// The skips so far, each with its torrent, shared by every start of a test's engine.
pub(in crate::engine) type Skips = Arc<Mutex<Vec<(TorrentId, Skipped)>>>;

#[derive(Debug, Clone, PartialEq)]
pub(in crate::engine) enum Landed {
    /// A result landed: what it was, its torrent, and its file if it's one's.
    One((u8, TorrentId, usize)),
    /// None was left, and it ticked, which started nothing more.
    Settled,
    /// None was left, and it ticked, which left something to wait for.
    Ticked(Left),
}

/// What a tick left to wait for.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::engine) struct Left {
    /// Jobs and checks under way ([`Actor::under_way`]).
    under_way: usize,
    /// A task's result is parked.
    task_parked: bool,
    /// The kinds of the messages queued, but the disk probes' reports.
    queued: Vec<&'static str>,
}

impl Actor {
    /// Notes a skip of torrent `id`'s size check, or of its read, if landing by hand.
    pub(super) fn skipped(&self, id: TorrentId, why: Skipped) {
        if let Some(landing) = &self.hooks.landing {
            landing.skips.lock().unwrap().push((id, why));
        }
    }

    /// What the actor is told, if it's not parked. What the watcher sees or librqbit's end of a check
    /// would say isn't kept: the tick finds it.
    pub(super) fn parked(&mut self, message: Message) -> Option<Message> {
        let Some(landing) = &mut self.hooks.landing else { return Some(message) };
        match message {
            Message::AddFinished { .. }
            | Message::Claim { .. }
            | Message::Probed { .. }
            | Message::OffRead { .. }
            | Message::Rechecked { .. }
            | Message::GoOn { .. }
            | Message::GrantOn { .. } => {
                landing.parked.get_mut().unwrap().push(message);
                None
            }
            Message::FilesChanged(_) | Message::Initialized(_) => None,
            message => Some(message),
        }
    }

    /// What's under way, less what the test holds. An add that waits for the actor to answer its claim isn't.
    fn under_way(&self) -> usize {
        let landing = self.hooks.landing.as_ref().expect("by hand");
        let checking =
            |t: &&super::Torrent| t.lib.torrent().is_some_and(|h| matches!(h.stats().state, TorrentStatsState::Initializing { .. }));
        let claimed = |m: &&Message| matches!(m, Message::Claim { reply, .. } if !reply.is_closed());
        let claims =
            landing.parked.lock().unwrap().iter().filter(claimed).count() + self.claims.values().filter(|reply| !reply.is_closed()).count();
        let jobs = Arc::strong_count(&self.hooks.jobs) - 1 + self.work.tasks.running() + self.torrents.values().filter(checking).count();
        jobs.saturating_sub((landing.held)(self) + claims)
    }

    /// Waits until every job started is over or held, and parks what they came to.
    async fn jobs_over(&mut self, inbox: &mut mpsc::Receiver<Message>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // Counted before the inbox is read: a job over by then has sent what it says.
            let jobs = Arc::strong_count(&self.hooks.jobs);
            while let Ok(message) = inbox.try_recv() {
                if let Some(message) = self.parked(message) {
                    self.handle(message).await;
                }
            }
            self.work.tasks.park();
            // Under way first, as it counts them too: one over between the two counts says so in the inbox, not read yet (#1298).
            if self.under_way() == 0 && jobs == Arc::strong_count(&self.hooks.jobs) {
                break;
            }
            assert!(Instant::now() < deadline, "{} of the engine's jobs never ended", self.under_way());
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    /// Both ticks, the size checks' held at one of the files it looks at. Not held, what its looks find lands with it.
    async fn tick(&mut self, at_size_check: Option<(usize, Arc<files::Gate>)>) {
        let lands = at_size_check.is_none();
        if self.polling() {
            self.poll_tick().await;
        }
        self.hooks.at_size_check = at_size_check;
        self.size_check_tick().await;
        self.hooks.at_size_check = None;
        if self.rounds_due.is_some_and(|due| due <= tokio::time::Instant::now()) {
            self.keep_rounds();
        }
        if lands {
            self.land_looks().await;
        }
    }

    /// Lands every look: whether there was any. They land before the rest, or after it, and are never counted, as when
    /// librqbit is heard of decides how many there are.
    async fn land_looks(&mut self) -> bool {
        let mut landed = false;
        while let Ok(looked) = self.looks.try_recv() {
            self.looks_landed(vec![looked]).await;
            self.run_steps().await;
            landed = true;
        }
        landed
    }

    /// [`Message::Tick`]: what it starts is over once it's answered, and hasn't landed.
    pub(super) async fn tick_by_hand(&mut self, at_size_check: Option<(usize, Arc<files::Gate>)>, inbox: &mut mpsc::Receiver<Message>) {
        self.tick(at_size_check).await;
        self.jobs_over(inbox).await;
    }

    /// Lands the first parked message, or (`last`) the last.
    async fn land_parked(&mut self, last: bool) -> Option<(u8, TorrentId, usize)> {
        let parked = self.hooks.landing.as_mut().expect("by hand").parked.get_mut().unwrap();
        let message = parked.remove(work::first(parked, last, order)?);
        let what = order(&message);
        self.handle(message).await;
        Some(what)
    }

    /// [`Message::Land`].
    pub(super) async fn land(&mut self, last: bool, inbox: &mut mpsc::Receiver<Message>) -> Landed {
        loop {
            self.jobs_over(inbox).await;
            // The last first: a look late, past whatever else can land.
            if !last && self.land_looks().await {
                continue;
            }
            // What parked before what ran, each the last of its own.
            if last && let Some(what) = self.land_parked(last).await {
                return Landed::One(what);
            }
            if let Some(done) = self.work.tasks.first(last) {
                let what = work::order(&done);
                if let Some(end) = came_to(done) {
                    self.task_ended(Ok(end)).await;
                }
                return Landed::One(what);
            }
            if let Ok(copied) = self.work.copied.try_recv() {
                self.move_copied(copied).await;
                self.run_steps().await;
            }
            if let Some(what) = self.land_parked(last).await {
                return Landed::One(what);
            }
            if !self.land_looks().await {
                break;
            }
        }
        self.tick(None).await;
        self.work.tasks.park();
        let left = self.left(inbox).await;
        match left.under_way == 0 && !left.task_parked && left.queued.is_empty() {
            true => Landed::Settled,
            false => Landed::Ticked(left),
        }
    }

    /// What's left to wait for after a tick, handling what's queued.
    async fn left(&mut self, inbox: &mut mpsc::Receiver<Message>) -> Left {
        // Counted before the inbox is read, as in `jobs_over`.
        let (under_way, task_parked) = (self.under_way(), !self.work.tasks.none_parked());
        // The probes report by the clock (the disks' every 200 ms in the model tests), so a tick
        // slower than that always ends with a report queued: nothing waits for one (#1400).
        let mut queued = Vec::new();
        for _ in 0..inbox.len() {
            let Ok(message) = inbox.try_recv() else { break };
            if !matches!(message, Message::Space(_) | Message::DefaultFolderProbe(_)) {
                queued.push(kind(&message));
            }
            if let Some(message) = self.parked(message) {
                self.handle(message).await;
            }
        }
        Left { under_way, task_parked, queued }
    }
}

fn kind(message: &Message) -> &'static str {
    match message {
        Message::Add { .. } => "Add",
        Message::Command { .. } => "Command",
        Message::Moves { .. } => "Moves",
        Message::Clashes { .. } => "Clashes",
        Message::FreeName { .. } => "FreeName",
        Message::OwnFolder { .. } => "OwnFolder",
        Message::Stream { .. } => "Stream",
        Message::AddFinished { .. } => "AddFinished",
        Message::Claim { .. } => "Claim",
        Message::Probed { .. } => "Probed",
        Message::FilesChanged(_) => "FilesChanged",
        Message::OffRead { .. } => "OffRead",
        Message::Rechecked { .. } => "Rechecked",
        Message::GoOn { .. } => "GoOn",
        Message::GrantOn { .. } => "GrantOn",
        Message::Initialized(_) => "Initialized",
        Message::Space(_) => "Space",
        Message::DefaultFolder(..) => "DefaultFolder",
        Message::DefaultFolderProbe(_) => "DefaultFolderProbe",
        Message::Stop(..) => "Stop",
        Message::Resume(..) => "Resume",
        Message::Seeding(_) => "Seeding",
        Message::HardToReach(_) => "HardToReach",
        Message::Undo(_) => "Undo",
        Message::Land(..) => "Land",
        Message::Tick(..) => "Tick",
        Message::Inspect(_) => "Inspect",
        Message::Kill(_) => "Kill",
    }
}

fn order(message: &Message) -> (u8, TorrentId, usize) {
    match message {
        Message::AddFinished { id, .. } => (6, *id, 0),
        Message::Claim { id, .. } => (7, *id, 0),
        Message::OffRead { id, index, .. } => (8, *id, *index),
        Message::Rechecked { id, .. } => (9, *id, 0),
        Message::GoOn { id, .. } => (10, *id, 0),
        Message::GrantOn { id, .. } => (11, *id, 0),
        _ => (12, 0, 0),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    use tokio::sync::mpsc;

    use super::super::{AddInto, default_folder};
    use super::*;
    use crate::engine::{Config, Engine, Probes, files, space};

    type Say = fn(proto::AbsolutePath) -> Message;

    /// A disk probe's report queued at every tick still settles; any other message doesn't (#1400).
    #[tokio::test]
    async fn only_a_probes_report_queued_after_a_tick_is_nothing_to_wait_for() {
        let folder = || proto::AbsolutePath::new("/nowhere").unwrap();
        // Sent each time the actor counts what's under way: before the tick, and after it.
        let twice: &[&str] = &["FilesChanged", "FilesChanged"];
        let cases: [(Say, &[&str]); 3] = [
            (|destination| Message::Space(space::Report { destination, found: space::Found::Stalled }), &[]),
            (|folder| Message::DefaultFolderProbe(default_folder::Report { folder, unavailable: None }), &[]),
            (|path| Message::FilesChanged(vec![path.to_path_buf()]), twice),
        ];
        for (message, queued) in cases {
            let dir = tempfile::tempdir().unwrap();
            let config = Config {
                data_dir: dir.path().join("data"),
                download_dir: dir.path().join("downloads"),
                listen_port: 0,
                upnp: false,
                offline: true,
                size_check_every: Duration::from_secs(3600),
                poll_every: Duration::from_secs(3600),
                trash: crate::engine::trash::into(dir.path().join("trash"), Default::default(), Default::default()),
                speed_limits: Default::default(),
                seeding: Default::default(),
            };
            let inbox: Arc<OnceLock<mpsc::Sender<Message>>> = Arc::default();
            let to = inbox.clone();
            let held: Held = Arc::new(move |_| {
                if let Some(to) = to.get() {
                    assert!(to.try_send(message(folder())).is_ok(), "room in the inbox");
                }
                0
            });
            let probes = Probes { landing: Some(held), ..Probes::real() };
            let add_into: AddInto =
                Arc::new(|session, id, add, destination, factory| Box::pin(super::super::add_into(session, id, add, destination, factory)));
            let engine = Engine::start_with(config, add_into, files::Factory::new(Arc::new(files::init_in)), probes).await.unwrap();
            inbox.set(engine.actor.clone()).ok().unwrap();
            let landed = engine.land(false).await.unwrap();
            let left = Left { under_way: 0, task_parked: false, queued: queued.to_vec() };
            assert_eq!(landed, if queued.is_empty() { Landed::Settled } else { Landed::Ticked(left) });
            engine.kill().await;
        }
    }
}
