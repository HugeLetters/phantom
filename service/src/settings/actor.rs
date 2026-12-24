//! The service's settings as an actor: one task owns them, the settings machine's state
//! ([`rules::State`]: the settings and their changes) and what the engine was last told. Clients'
//! changes and undos are messages to it ([`SettingsActor`]), taken one at a time in the order
//! they came, each answered once it's carried out: saved, told to the engine and, for UPnP or a port
//! it doesn't listen on, the engine started again. It starts every engine: the first, as the service starts,
//! and a restart's, from inside the change it's carrying out, so the port that start decides is
//! its own too. Everyone else reads the settings it last published.

use std::path::PathBuf;
use std::sync::Weak;

use anyhow::Result;
use proto::{Refusal, ServiceError, Setting};
use settings_changes as rules;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::info;

use super::Settings;
use crate::engine::{self, Destination, Failure};
use crate::run::{Lease, Running};

/// What the actor asks of the service it runs in, which owns the lifetime and the engine slot
/// alone (`run::Service`).
pub(crate) trait Effects: Send + Sync + 'static {
    /// The engine, to carry a change out on: at once, or once a restart is over; refused once the
    /// service is stopping.
    fn engine(&self) -> impl Future<Output = Result<Lease, Refusal>> + Send;

    /// The settings as the actor last published them, as clients see them with what `running`
    /// listens on.
    fn client_settings(&self, running: &Running) -> proto::Settings;

    /// The settings changed: counts up [`proto::Configured::at`], so every subscriber sends them
    /// again. The new count.
    fn configured(&self) -> u64;

    fn keep_awake(&self, on: bool);

    /// Has `main`'s loop restart the engine: it asks for the next one ([`SettingsActor::start`]).
    /// Ends once that restart won't ask any longer ([`lifetime::restart_gone`]).
    ///
    /// [`lifetime::restart_gone`]: crate::lifetime::restart_gone
    fn ask_restart(&self) -> impl Future<Output = ()> + Send;

    /// Starts the next engine as `settings` say ([`Running::start`]).
    fn start(&self, settings: &mut Settings, carried: engine::WaitingMoves) -> impl Future<Output = Result<Running>> + Send;
}

/// The handle: every change is a message to the actor's task.
pub struct SettingsActor {
    inbox: mpsc::UnboundedSender<Message>,
    starts: mpsc::UnboundedSender<Start>,
    published: watch::Receiver<rules::State>,
}

enum Message {
    Set { setting: Setting, by: Option<u64>, reply: oneshot::Sender<Result<proto::SettingSet, Failure>> },
    Undo { reply: oneshot::Sender<Result<proto::SettingUndone, Failure>> },
}

/// A restart's ask: the next engine, started as the settings say, with the Moves the one before
/// didn't start.
struct Start {
    carried: engine::WaitingMoves,
    reply: oneshot::Sender<Result<Running>>,
}

impl SettingsActor {
    /// The handle, and the actor holding `state`, which the running engine was started with,
    /// keeping it in the data dir `dir`; it runs once given its service ([`Core::run`]).
    pub fn new(state: rules::State, dir: PathBuf) -> (Self, Core) {
        let (inbox, mailbox) = mpsc::unbounded_channel();
        let (starts, asked) = mpsc::unbounded_channel();
        let (publish, published) = watch::channel(state.clone());
        let core = Core { world: state.settings.clone(), state, dir, mailbox, asked, publish };
        (Self { inbox, starts, published }, core)
    }

    /// `SetSetting`: answered once it's carried out.
    pub async fn set(&self, setting: Setting, by: Option<u64>) -> Result<proto::SettingSet, Failure> {
        let (reply, answer) = oneshot::channel();
        let _ = self.inbox.send(Message::Set { setting, by, reply });
        answer.await.unwrap_or(Err(Refusal::Stopping.into()))
    }

    /// `UndoSetting`: answered once it's carried out.
    pub async fn undo(&self) -> Result<proto::SettingUndone, Failure> {
        let (reply, answer) = oneshot::channel();
        let _ = self.inbox.send(Message::Undo { reply });
        answer.await.unwrap_or(Err(Refusal::Stopping.into()))
    }

    /// The next engine: the first, or a restart's, which the actor asked for and waits for.
    pub async fn start(&self, carried: engine::WaitingMoves) -> Result<Running> {
        let (reply, started) = oneshot::channel();
        let _ = self.starts.send(Start { carried, reply });
        started.await.map_err(|_| anyhow::anyhow!("the settings are gone"))?
    }

    /// The settings and their changes, as the actor last published them.
    pub fn now(&self) -> rules::State {
        self.published.borrow().clone()
    }
}

/// The actor's state and its mailbox, without the task.
pub struct Core {
    state: rules::State,
    /// The settings the engine and the keeping awake were last told ([`rules::next`]'s world).
    world: rules::Settings,
    /// The data dir, where `settings.json` is.
    dir: PathBuf,
    mailbox: mpsc::UnboundedReceiver<Message>,
    asked: mpsc::UnboundedReceiver<Start>,
    publish: watch::Sender<rules::State>,
}

impl Core {
    /// Takes each message in turn until the service is gone, and starts the first engine when
    /// asked. It holds the service only while it carries one out, and lets go before answering, so
    /// nothing outlives the service.
    pub async fn run(mut self, service: Weak<impl Effects>) {
        loop {
            let next = tokio::select! {
                biased;
                Some(start) = self.asked.recv() => Err(start),
                message = self.mailbox.recv() => Ok(message),
            };
            let Some(service) = service.upgrade() else { return };
            let message = match next {
                Ok(Some(message)) => message,
                Ok(None) => return,
                Err(start) => {
                    self.start(&*service, start).await;
                    continue;
                }
            };
            match message {
                Message::Set { setting, by, reply } => {
                    let answer = self.set(&*service, setting, by).await;
                    drop(service);
                    let _ = reply.send(answer);
                }
                Message::Undo { reply } => {
                    let answer = self.undo(&*service).await;
                    drop(service);
                    let _ = reply.send(answer);
                }
            }
        }
    }

    /// Changes one setting, as [`rules`] decide, and saves them. A default destination is looked
    /// at as an add's is: one that doesn't exist is never created. One that changes the value is a
    /// settings change, `by` the client's id for it, from the moment it's saved.
    async fn set(&mut self, service: &impl Effects, setting: Setting, by: Option<u64>) -> Result<proto::SettingSet, Failure> {
        let set = rules::Command::set(setting, by, |folder| Destination::parse(folder.clone()).err());
        let after = rules::decide(&self.state, &rules::Event::Command(set))?;
        self.apply(service, after).await
    }

    /// Undoes the newest settings change: its setting goes back to what it was, as [`rules`]
    /// decide. Taken off first, so one refused is gone.
    async fn undo(&mut self, service: &impl Effects) -> Result<proto::SettingUndone, Failure> {
        let after = rules::decide(&self.state, &rules::Event::Command(rules::Command::Undo))?;
        let change = self.state.changes.newest().cloned().expect("an undo decided takes the newest");
        self.state.changes = after.changes.clone();
        self.published();
        service.configured();
        let settings = self.apply(service, after).await?.settings;
        Ok(proto::SettingUndone { change, settings })
    }

    /// Goes to the settings decided `after`, carrying out what [`rules::next`] says. UPnP, or
    /// a port the engine doesn't listen on, has `main`'s loop restart it, and is answered once it's
    /// back.
    async fn apply(&mut self, service: &impl Effects, after: rules::State) -> Result<proto::SettingSet, Failure> {
        // Refused before anything is saved, as when the service is stopping: what's saved is what's
        // applied. Let go before a restart, which waits for every holder of the engine.
        let running = self.engine(service).await?;
        super::save(&after.settings, &self.dir)?;
        let before = std::mem::replace(&mut self.state.settings, after.settings.clone());
        let before = rules::State { settings: before, changes: self.state.changes.clone() };
        // The settings as saved; their change once it's carried out, with the count.
        self.published();
        let mut restarts = false;
        while let Some(todo) = rules::next(&after, &self.world, running.listening_on) {
            match &todo {
                rules::Do::KeepAwake(on) => service.keep_awake(*on),
                // Once the change is in: the next engine starts with every setting.
                rules::Do::Restart => restarts = true,
                rules::Do::SetLimits(limits) => running.engine.set_limits(*limits),
                rules::Do::SetSeeding(seeding) => running.engine.set_seeding((*seeding).into()).await,
                rules::Do::SetDefaultDestination(folder) => running.engine.set_default_destination(folder.clone()).await,
            }
            self.world = rules::carried_out(&self.world, &todo, &after);
        }
        self.world = after.settings.clone();
        drop(running);
        self.state = after;
        self.published();
        let change = self.state.made_since(&before);
        let at = service.configured();
        if restarts {
            self.restart(service).await?;
        }
        Ok(proto::SettingSet { settings: service.client_settings(&*self.engine(service).await?), change, at })
    }

    /// The engine, to carry a change out on, once it's up. A change that came while the service
    /// started waits for the first engine, which only this actor starts: so it starts it meanwhile.
    async fn engine(&mut self, service: &impl Effects) -> Result<Lease, Refusal> {
        loop {
            let start = tokio::select! {
                biased;
                Some(start) = self.asked.recv() => start,
                running = service.engine() => return running,
            };
            self.start(service, start).await;
        }
    }

    /// Starts the engine asked for, as the settings are now; the port that start decides is kept
    /// (saved, published) only once it's started. Why it didn't start, if it didn't.
    async fn start(&mut self, service: &impl Effects, Start { carried, reply }: Start) -> Option<String> {
        let mut settings = self.state.settings.clone();
        let started = service.start(&mut settings, carried).await;
        let failed = started.as_ref().err().map(|e| format!("{e:#}"));
        if started.is_ok() {
            if settings.listen_port != self.state.settings.listen_port {
                super::keep_port(&settings, &self.dir);
            }
            self.state.settings = settings.clone();
            self.world = settings;
            self.published();
        }
        let _ = reply.send(started);
        failed
    }

    /// Has `main`'s loop restart the engine, and starts the next one when it asks; refused, as
    /// once the service is stopping, it never asks.
    async fn restart(&mut self, service: &impl Effects) -> Result<(), Failure> {
        let gone = service.ask_restart();
        let asked = tokio::select! {
            biased;
            asked = self.asked.recv() => asked,
            () = gone => None,
        };
        let Some(start) = asked else { return Err(Refusal::Stopping.into()) };
        let settings = &self.state.settings;
        info!(port = ?settings.listen_port, upnp = settings.upnp, "restarting the engine with new settings");
        // A failed restart is answered before it stops the service: its error comes first.
        match self.start(service, start).await {
            Some(detail) => Err(ServiceError::NotRestarted { detail }.into()),
            None => Ok(()),
        }
    }

    fn published(&self) {
        self.publish.send_replace(self.state.clone());
    }
}
