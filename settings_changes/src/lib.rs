//! The service's settings as a machine (#221), the real service's and the GUI's fake's: what a
//! client's `SetSetting` or `UndoSetting` does to them, and what the service carries out so the
//! engine runs with them. Its [`State`] is the [`Settings`] as `settings.json` keeps them and the
//! [`Changes`] an `UndoSetting` takes back. [`decide`] holds every rule of a change: what each
//! setting's value is (a default for `None`, the port as [`port`] decides it), what's refused and
//! why (a limit out of range; a folder that can't be reached, a fact the shell looks up and sends
//! with the command), and which changes count (one that changes the value). [`next`] says what
//! makes the world (what the engine and the keeping awake were last told) match: a [`Do`] at a time,
//! level-triggered. Pure: the service and the fake each carry it out, the one against a real
//! engine and `settings.json`, the other against nothing but memory.
//!
//! [`Changes`]: each change of a setting that took effect, with what its setting was before,
//! newest last, the last [`SettingChange::KEPT`]. An `UndoSetting` takes the newest, whoever made
//! it. In memory only: a new service starts with none. Every change has its own `seq`, larger than
//! any before, from the number it's started at (the service's start, in nanoseconds, so a later
//! service's are larger and never one a client still holds).

#![deny(clippy::wildcard_enum_match_arm)]

pub mod port;

use std::collections::VecDeque;
use std::num::NonZeroU16;

use proto::{
    AbsolutePath, Ratio, Refusal, SeedTime, SeedingLimit, SeedingLimits, Setting, SettingChange, SettingName, SpeedLimit, SpeedLimits,
    Unavailable,
};
use serde::{Deserialize, Serialize};

use port::State as ListenPort;

/// The settings as the service keeps them in `settings.json`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(from = "File", into = "File")]
pub struct Settings {
    /// Port for incoming peer connections ([`port`]).
    pub listen_port: ListenPort,
    /// Ask the router to forward the port to us.
    pub upnp: bool,
    /// Where an add that names no destination goes. None: clients ask on every add.
    pub default_destination: Option<AbsolutePath>,
    /// Keep the Mac awake while a torrent downloads.
    pub keep_awake: bool,
    /// For all torrents together, set on the running engine.
    pub speed_limits: SpeedLimits,
    /// When a finished torrent stops seeding (#123).
    pub seeding: SeedingLimits,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            listen_port: ListenPort::Unpicked,
            upnp: true,
            default_destination: None,
            keep_awake: false,
            speed_limits: SpeedLimits::default(),
            seeding: SeedingLimits::default(),
        }
    }
}

/// `settings.json` as written, the same since before [`ListenPort`]: its port is two fields, 0
/// meaning not picked yet. A file pinning 0 is unpicked.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct File {
    listen_port: u16,
    listen_port_pinned: bool,
    upnp: bool,
    default_destination: Option<AbsolutePath>,
    keep_awake: bool,
    /// Bytes per second; one that isn't a [`SpeedLimit`] doesn't decode, so it's reset.
    download_limit: Option<SpeedLimit>,
    upload_limit: Option<SpeedLimit>,
    /// In hundredths, and minutes; one out of range doesn't decode, so it's reset.
    seed_ratio: Option<Ratio>,
    seed_time: Option<SeedTime>,
}

impl Default for File {
    fn default() -> Self {
        Settings::default().into()
    }
}

impl From<File> for Settings {
    fn from(file: File) -> Self {
        let listen_port = match (NonZeroU16::new(file.listen_port), file.listen_port_pinned) {
            (None, _) => ListenPort::Unpicked,
            (Some(port), false) => ListenPort::Picked(port),
            (Some(port), true) => ListenPort::Pinned(port),
        };
        Self {
            listen_port,
            upnp: file.upnp,
            default_destination: file.default_destination,
            keep_awake: file.keep_awake,
            speed_limits: SpeedLimits { download: file.download_limit, upload: file.upload_limit },
            seeding: SeedingLimits { ratio: file.seed_ratio, time: file.seed_time },
        }
    }
}

impl From<Settings> for File {
    fn from(settings: Settings) -> Self {
        Self {
            listen_port: settings.listen_port.port().map_or(0, NonZeroU16::get),
            listen_port_pinned: matches!(settings.listen_port, ListenPort::Pinned(_)),
            upnp: settings.upnp,
            default_destination: settings.default_destination,
            keep_awake: settings.keep_awake,
            download_limit: settings.speed_limits.download,
            upload_limit: settings.speed_limits.upload,
            seed_ratio: settings.seeding.ratio,
            seed_time: settings.seeding.time,
        }
    }
}

/// The fields of `settings.json` the service keeps itself: a person doesn't set whether a port is
/// pinned.
pub const INTERNAL: [&str; 1] = ["listen_port_pinned"];

/// The settings and the changes an `UndoSetting` takes back.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    pub settings: Settings,
    pub changes: Changes<Settings>,
}

impl State {
    /// `settings` with no changes yet; the first change's `seq` is `first`.
    pub fn new(settings: Settings, first: u64) -> Self {
        Self { settings, changes: Changes::new(first) }
    }

    /// The change this state has that `before` didn't: the one a [`Command::Set`] made, if it
    /// counts.
    pub fn made_since(&self, before: &State) -> Option<SettingChange> {
        self.changes.kept.back().map(|(change, _)| change).filter(|change| change.seq >= before.changes.next).cloned()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Command(Command),
    Observed(Observed),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// A client's `SetSetting`, `by` its id for it, with why the folder it names can't be
    /// reached, if it names one that can't: the shell looks ([`Command::set`]), and nothing else
    /// reads it.
    Set { setting: Setting, by: Option<u64>, unreachable: Option<Unavailable> },
    /// `UndoSetting`: the newest change taken back.
    Undo,
}

impl Command {
    /// `setting`, `by` a client; `look` says why a folder can't be reached, and is asked only of
    /// the default destination's.
    pub fn set(setting: Setting, by: Option<u64>, look: impl FnOnce(&AbsolutePath) -> Option<Unavailable>) -> Self {
        let unreachable = match &setting {
            Setting::DefaultDestination(Some(folder)) => look(folder),
            Setting::DefaultDestination(None)
            | Setting::ListenPort(_)
            | Setting::Upnp(_)
            | Setting::KeepAwake(_)
            | Setting::SpeedLimit { .. }
            | Setting::StopSeeding { .. } => None,
        };
        Command::Set { setting, by, unreachable }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// The engine started (again): the port it decided ([`port::Observed::Starting`]).
    Started(port::Observed),
}

/// What the shell carries out so the world runs with the settings.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    KeepAwake(bool),
    /// A new listener or UPnP: librqbit can't change either while it runs, so the engine starts
    /// again, with every setting.
    Restart,
    SetLimits(SpeedLimits),
    SetSeeding(SeedingLimits),
    SetDefaultDestination(Option<AbsolutePath>),
}

/// What `event` does to the settings. A change of a setting to a new value is the newest change; a
/// change to the value it has is taken, and no change. An undo takes the newest back as a change
/// made by hand would set it, but a default folder isn't looked at: one that can't be reached now
/// goes back, and the engine watching it says so.
pub fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
    match event {
        Event::Command(Command::Set { setting, by, unreachable }) => {
            let settings = set(&state.settings, setting, unreachable.as_ref())?;
            let mut changes = state.changes.clone();
            let name = setting.name();
            if restored(name, &settings, &state.settings) != settings {
                changes.push(name, *by, state.settings.clone());
            }
            Ok(State { settings, changes })
        }
        Event::Command(Command::Undo) => {
            let mut changes = state.changes.clone();
            let (change, was) = changes.take_newest().ok_or(Refusal::NothingToUndo)?;
            Ok(State { settings: restored(change.name, &state.settings, &was), changes })
        }
        Event::Observed(Observed::Started(started)) => {
            let Ok(listen_port) = port::decide(&state.settings.listen_port, &port::Event::Observed(*started));
            Ok(State { settings: Settings { listen_port, ..state.settings.clone() }, changes: state.changes.clone() })
        }
    }
}

/// `settings` with `setting` set, or why it's refused.
fn set(settings: &Settings, setting: &Setting, unreachable: Option<&Unavailable>) -> Result<Settings, Refusal> {
    let mut new = settings.clone();
    match setting {
        Setting::DefaultDestination(Some(folder)) => match unreachable {
            Some(reason) => return Err(Refusal::DefaultDestination { reason: reason.clone() }),
            None => new.default_destination = Some(folder.clone()),
        },
        Setting::DefaultDestination(None) => new.default_destination = None,
        Setting::ListenPort(port) => {
            let command = port.map_or(port::Command::Unset, port::Command::Set);
            let Ok(decided) = port::decide(&new.listen_port, &port::Event::Command(command));
            new.listen_port = decided;
        }
        Setting::Upnp(upnp) => new.upnp = upnp.unwrap_or(Settings::default().upnp),
        Setting::KeepAwake(on) => new.keep_awake = on.unwrap_or(Settings::default().keep_awake),
        Setting::StopSeeding { at, value } => {
            let refused = |problem| Refusal::StopSeeding { at: *at, problem };
            match at {
                SeedingLimit::Ratio => new.seeding.ratio = value.map(Ratio::new).transpose().map_err(refused)?,
                SeedingLimit::Time => new.seeding.time = value.map(SeedTime::new).transpose().map_err(refused)?,
            }
        }
        Setting::SpeedLimit { direction, bytes_per_sec } => {
            let limit = bytes_per_sec.map(SpeedLimit::new).transpose();
            new.speed_limits.set(*direction, limit.map_err(|problem| Refusal::SpeedLimit { direction: *direction, problem })?);
        }
    }
    Ok(new)
}

/// `now` with the setting `name` as it is in `was`.
pub fn restored(name: SettingName, now: &Settings, was: &Settings) -> Settings {
    let mut back = now.clone();
    match name {
        SettingName::DefaultDestination => back.default_destination = was.default_destination.clone(),
        SettingName::ListenPort => back.listen_port = was.listen_port,
        SettingName::Upnp => back.upnp = was.upnp,
        SettingName::KeepAwake => back.keep_awake = was.keep_awake,
        SettingName::DownloadLimit => back.speed_limits.download = was.speed_limits.download,
        SettingName::UploadLimit => back.speed_limits.upload = was.speed_limits.upload,
        SettingName::SeedRatio => back.seeding.ratio = was.seeding.ratio,
        SettingName::SeedTime => back.seeding.time = was.seeding.time,
    }
    back
}

/// What makes `world`, the settings the engine and the keeping awake were last told, match the
/// state: keeping awake first, then a restart for a new listener or UPnP (the engine starts with
/// every setting), then what the running engine is told. Nothing else restarts, even while a
/// pinned port is taken.
pub fn next(state: &State, world: &Settings) -> Option<Do> {
    let settings = &state.settings;
    if settings.keep_awake != world.keep_awake {
        Some(Do::KeepAwake(settings.keep_awake))
    } else if settings.listen_port != world.listen_port || settings.upnp != world.upnp {
        Some(Do::Restart)
    } else if settings.speed_limits != world.speed_limits {
        Some(Do::SetLimits(settings.speed_limits))
    } else if settings.seeding != world.seeding {
        Some(Do::SetSeeding(settings.seeding))
    } else if settings.default_destination != world.default_destination {
        Some(Do::SetDefaultDestination(settings.default_destination.clone()))
    } else {
        None
    }
}

/// `world` once `todo`, which [`next`] gave for `state`, is carried out.
pub fn carried_out(world: &Settings, todo: &Do, state: &State) -> Settings {
    let mut world = world.clone();
    match todo {
        Do::KeepAwake(on) => world.keep_awake = *on,
        Do::Restart => world = Settings { keep_awake: world.keep_awake, ..state.settings.clone() },
        Do::SetLimits(limits) => world.speed_limits = *limits,
        Do::SetSeeding(seeding) => world.seeding = *seeding,
        Do::SetDefaultDestination(folder) => world.default_destination = folder.clone(),
    }
    world
}

/// The settings as a [`machine::Machine`]: [`decide`] and [`next`].
/// Only the tests' harness takes a machine by its type.
#[cfg(test)]
pub struct SettingsMachine;

#[cfg(test)]
impl machine::Machine for SettingsMachine {
    type State = State;
    type Event = Event;
    type Refusal = Refusal;
    type World = Settings;
    type Do = Do;

    fn decide(state: &State, event: &Event) -> Result<State, Refusal> {
        decide(state, event)
    }

    fn next(state: &State, world: &Settings) -> Option<Do> {
        next(state, world)
    }
}

/// The changes, each with `T`, what its setting was before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Changes<T> {
    kept: VecDeque<(SettingChange, T)>,
    next: u64,
}

impl<T> Changes<T> {
    /// None yet; the first change's `seq` is `first`.
    pub fn new(first: u64) -> Self {
        Self { kept: VecDeque::new(), next: first }
    }

    /// A change of `name`, `by` its client's id for it, whose setting was `was`: the newest. The
    /// oldest goes once there are more than [`SettingChange::KEPT`].
    pub fn push(&mut self, name: SettingName, by: Option<u64>, was: T) -> SettingChange {
        let change = SettingChange { seq: self.next, name, by };
        self.next += 1;
        self.kept.push_back((change.clone(), was));
        if self.kept.len() > SettingChange::KEPT {
            self.kept.pop_front();
        }
        change
    }

    /// The newest, taken off.
    pub fn take_newest(&mut self) -> Option<(SettingChange, T)> {
        self.kept.pop_back()
    }

    /// The newest, as clients see it: what an undo would take.
    pub fn newest(&self) -> Option<&SettingChange> {
        self.kept.back().map(|(change, _)| change)
    }

    /// Every change kept, oldest first, as clients see them.
    pub fn listed(&self) -> Vec<SettingChange> {
        self.kept.iter().map(|(change, _)| change.clone()).collect()
    }
}

#[cfg(test)]
#[cfg_attr(test, allow(clippy::wildcard_enum_match_arm))]
mod tests;
