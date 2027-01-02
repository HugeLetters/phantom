//! The settings, their values and their changes.

use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::*;

/// A share ratio, uploaded ÷ Size, in hundredths (2.0 is 200): from 0.01 to 1000.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct Ratio(NonZeroU32);

impl Ratio {
    pub const MAX_HUNDREDTHS: u64 = 100_000;

    pub fn new(hundredths: u64) -> Result<Self, LimitProblem> {
        match hundredths {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_HUNDREDTHS => Ok(Self(NonZeroU32::new(hundredths as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn hundredths(self) -> u64 {
        self.0.get().into()
    }
}

impl TryFrom<u64> for Ratio {
    type Error = String;

    fn try_from(hundredths: u64) -> Result<Self, String> {
        Self::new(hundredths).map_err(|problem| format!("{hundredths} hundredths isn't a ratio: {problem:?}"))
    }
}

impl From<Ratio> for u64 {
    fn from(ratio: Ratio) -> u64 {
        ratio.hundredths()
    }
}

/// How long to seed, in whole minutes: from a minute to ten years.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SeedTime(NonZeroU32);

impl SeedTime {
    pub const MAX_MINUTES: u64 = 10 * 366 * 24 * 60;

    pub fn new(minutes: u64) -> Result<Self, LimitProblem> {
        match minutes {
            0 => Err(LimitProblem::TooLow),
            1..=Self::MAX_MINUTES => Ok(Self(NonZeroU32::new(minutes as u32).expect("at least 1"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn minutes(self) -> u64 {
        self.0.get().into()
    }

    pub fn duration(self) -> Duration {
        Duration::from_secs(self.minutes() * 60)
    }
}

impl TryFrom<u64> for SeedTime {
    type Error = String;

    fn try_from(minutes: u64) -> Result<Self, String> {
        Self::new(minutes).map_err(|problem| format!("{minutes} minutes isn't a seeding time: {problem:?}"))
    }
}

impl From<SeedTime> for u64 {
    fn from(time: SeedTime) -> u64 {
        time.minutes()
    }
}

/// When a finished torrent stops seeding, for all of them: at a ratio, after a time, whichever
/// comes first; `None` never.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeedingLimits {
    pub ratio: Option<Ratio>,
    pub time: Option<SeedTime>,
}

/// One of the two seeding limits.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SeedingLimit {
    Ratio,
    Time,
}

/// The seeding limit a torrent reached, at its value: why it's Done.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(tag = "limit", content = "at", rename_all = "snake_case")]
pub enum Reached {
    Ratio(Ratio),
    Time(SeedTime),
}

/// Which way data goes: downloaded from peers, or uploaded to them.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Download,
    Upload,
}

impl Direction {
    pub const BOTH: [Direction; 2] = [Direction::Download, Direction::Upload];
}

/// A speed limit for all torrents together, in bytes per second: from [`SpeedLimit::MIN`] to
/// [`SpeedLimit::MAX`].
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(try_from = "u64", into = "u64")]
pub struct SpeedLimit(NonZeroU32);

/// Why a number can't be a [`SpeedLimit`], a [`Ratio`] or a [`SeedTime`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitProblem {
    /// Below the least it holds.
    TooLow,
    /// Above the most it holds.
    TooHigh,
}

impl SpeedLimit {
    /// One 16 KiB block a second: librqbit asks its rate limiter for a whole block at once. Below one,
    /// upstream's librqbit fails every request; only our fork goes on (#933).
    pub const MIN: u64 = 16 * 1024;
    /// The most librqbit's limiter holds: `u32::MAX`, just under 4 GiB/s.
    pub const MAX: u64 = u32::MAX as u64;

    pub fn new(bytes_per_sec: u64) -> Result<Self, LimitProblem> {
        match bytes_per_sec {
            ..Self::MIN => Err(LimitProblem::TooLow),
            Self::MIN..=Self::MAX => Ok(Self(NonZeroU32::new(bytes_per_sec as u32).expect("at least MIN"))),
            _ => Err(LimitProblem::TooHigh),
        }
    }

    pub fn bytes_per_sec(self) -> NonZeroU32 {
        self.0
    }
}

impl TryFrom<u64> for SpeedLimit {
    type Error = String;

    fn try_from(bytes_per_sec: u64) -> Result<Self, String> {
        Self::new(bytes_per_sec).map_err(|problem| format!("{bytes_per_sec} B/s isn't a speed limit: {problem:?}"))
    }
}

impl From<SpeedLimit> for u64 {
    fn from(limit: SpeedLimit) -> u64 {
        limit.0.get().into()
    }
}

/// The speed limits for all torrents together, each way; `None` is unlimited.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpeedLimits {
    pub download: Option<SpeedLimit>,
    pub upload: Option<SpeedLimit>,
}

impl SpeedLimits {
    pub fn get(&self, direction: Direction) -> Option<SpeedLimit> {
        match direction {
            Direction::Download => self.download,
            Direction::Upload => self.upload,
        }
    }

    pub fn set(&mut self, direction: Direction, limit: Option<SpeedLimit>) {
        match direction {
            Direction::Download => self.download = limit,
            Direction::Upload => self.upload = limit,
        }
    }
}

/// The service's settings at one moment, and the changes it can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Configured {
    /// Counts up with every change of the settings, from the service's start in nanoseconds, so a
    /// later service's are larger: a client keeps the settings of the largest it has seen, as
    /// snapshots from different connections can come in either order.
    pub at: u64,
    pub settings: Settings,
    /// The settings changes an `UndoSetting` can undo, oldest first: the last
    /// [`SettingChange::KEPT`], in memory only, so a restart of the service clears them.
    pub changes: Vec<SettingChange>,
}

/// A change of one setting that an `UndoSetting` can undo.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingChange {
    /// Which change it is: each has its own, larger than any before, from the service's start in
    /// nanoseconds.
    pub seq: u64,
    pub name: SettingName,
    /// The id its client gave it (`SetSetting`'s `by`), if it gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<u64>,
}

impl SettingChange {
    /// How many changes are kept.
    pub const KEPT: usize = 20;
}

/// What a `SetSetting` did: the settings now, and the change it made on the service's settings
/// changes, which a client places by it whatever comes first, this or a snapshot listing it; `None`
/// when the value was already that.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingSet {
    pub settings: Settings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<SettingChange>,
    /// [`Configured::at`] once the change was made: a snapshot's settings from before it are older.
    pub at: u64,
}

/// What an `UndoSetting` undid, and the settings now: its setting back to what it was.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct SettingUndone {
    pub change: SettingChange,
    pub settings: Settings,
}

/// A service setting, by what changes: each [`Setting`] sets one.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum SettingName {
    DefaultDestination,
    ListenPort,
    Upnp,
    StartNewTorrents,
    KeepAwake,
    DownloadLimit,
    UploadLimit,
    SeedRatio,
    SeedTime,
}

impl SettingName {
    /// Every setting: a new one is a row here (`service/RECIPES.md`).
    pub const ALL: [SettingName; 9] = [
        SettingName::DefaultDestination,
        SettingName::ListenPort,
        SettingName::Upnp,
        SettingName::StartNewTorrents,
        SettingName::KeepAwake,
        SettingName::DownloadLimit,
        SettingName::UploadLimit,
        SettingName::SeedRatio,
        SettingName::SeedTime,
    ];

    /// Its name in `settings.json`.
    pub const fn key(self) -> &'static str {
        match self {
            SettingName::DefaultDestination => "default_destination",
            SettingName::ListenPort => "listen_port",
            SettingName::Upnp => "upnp",
            SettingName::StartNewTorrents => "start_new_torrents",
            SettingName::KeepAwake => "keep_awake",
            SettingName::DownloadLimit => "download_limit",
            SettingName::UploadLimit => "upload_limit",
            SettingName::SeedRatio => "seed_ratio",
            SettingName::SeedTime => "seed_time",
        }
    }
}

impl Setting {
    /// The setting it sets.
    pub fn name(&self) -> SettingName {
        match self {
            Setting::DefaultDestination(_) => SettingName::DefaultDestination,
            Setting::ListenPort(_) => SettingName::ListenPort,
            Setting::Upnp(_) => SettingName::Upnp,
            Setting::StartNewTorrents(_) => SettingName::StartNewTorrents,
            Setting::KeepAwake(_) => SettingName::KeepAwake,
            Setting::SpeedLimit { direction: Direction::Download, .. } => SettingName::DownloadLimit,
            Setting::SpeedLimit { direction: Direction::Upload, .. } => SettingName::UploadLimit,
            Setting::SeedRatio(_) => SettingName::SeedRatio,
            Setting::SeedTime(_) => SettingName::SeedTime,
        }
    }
}

/// The service's settings, the answer to `Settings`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Where an add that names no destination goes. Without one, clients ask for a destination
    /// on every add.
    pub default_destination: Option<AbsolutePath>,
    /// Why `default_destination` can't be reached now, if it can't: the same as every snapshot
    /// says, as the service watches it. `None` while it can, or there's none.
    pub default_destination_unavailable: Option<Unavailable>,
    pub listen_port: ListenPort,
    /// The port peers reach it on now: `listen_port`'s, or a temporary one while a pinned port is
    /// taken by another program.
    pub listening_on: NonZeroU16,
    /// Ask the router to forward the port (UPnP).
    pub upnp: bool,
    /// An added torrent starts at once; off, it's added paused (#1962).
    pub start_new_torrents: bool,
    /// Keep the computer from going to sleep while a torrent downloads, fetches its info or checks; the display still may.
    pub keep_awake: bool,
    /// For all torrents together; applied at once, without restarting them.
    pub speed_limits: SpeedLimits,
    /// When a finished torrent stops seeding.
    pub seeding: SeedingLimits,
}

/// The port for incoming peer connections: picked once at random and kept, so a forward set up by
/// hand on a router keeps working, or pinned by the user and never changed automatically.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ListenPort {
    /// Picked by the service; replaced only when another program has taken it.
    Picked(NonZeroU16),
    /// Set by the user; while another program has it, the service listens on a temporary port.
    Pinned(NonZeroU16),
}

impl ListenPort {
    pub fn port(self) -> NonZeroU16 {
        match self {
            ListenPort::Picked(port) | ListenPort::Pinned(port) => port,
        }
    }
}

/// One setting with its new value; `None` unsets it, which is its default.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "name", content = "value", rename_all = "snake_case")]
pub enum Setting {
    /// A folder that exists; `None`: no default, so every add asks.
    DefaultDestination(Option<AbsolutePath>),
    /// Pin the port; `None`: the service picks it, keeping a pinned one (as picked) until another
    /// program takes it.
    ListenPort(Option<NonZeroU16>),
    /// `None`: on.
    Upnp(Option<bool>),
    /// `None`: on.
    StartNewTorrents(Option<bool>),
    /// `None`: off.
    KeepAwake(Option<bool>),
    /// `None`: unlimited.
    SpeedLimit { direction: Direction, limit: Option<SpeedLimit> },
    /// Stop seeding at this ratio; `None`: never.
    SeedRatio(Option<Ratio>),
    /// Stop seeding after this long; `None`: never.
    SeedTime(Option<SeedTime>),
}

#[cfg(test)]
mod speed_limit_tests {
    use proptest::prelude::*;

    use super::*;

    /// A limit as a setting is read at its bounds, and one past either doesn't decode, so the
    /// request that holds it is a bad one.
    #[test]
    fn a_setting_holds_a_limit_up_to_its_bounds() {
        let speed = |n: u64| format!(r#"{{"name":"speed_limit","value":{{"direction":"upload","limit":{n}}}}}"#);
        let ratio = |n: u64| format!(r#"{{"name":"seed_ratio","value":{n}}}"#);
        let time = |n: u64| format!(r#"{{"name":"seed_time","value":{n}}}"#);
        type Case = (fn(u64) -> String, u64, u64);
        let settings: [Case; 3] =
            [(speed, SpeedLimit::MIN, SpeedLimit::MAX), (ratio, 1, Ratio::MAX_HUNDREDTHS), (time, 1, SeedTime::MAX_MINUTES)];
        for (json, min, max) in settings {
            for (n, holds) in [(min - 1, false), (min, true), (max, true), (max + 1, false)] {
                let read = serde_json::from_str::<Setting>(&json(n));
                assert_eq!(read.is_ok(), holds, "{}: {read:?}", json(n));
                if let Ok(setting) = read {
                    assert_eq!(serde_json::to_string(&setting).unwrap(), json(n), "and written as read");
                }
            }
        }
    }

    proptest! {
        /// A number is a limit exactly from MIN to MAX, and goes over the wire as it is; any other
        /// is refused, why, and doesn't decode.
        #[test]
        fn a_limit_is_a_number_from_min_to_max(bytes in prop_oneof![0..SpeedLimit::MIN, SpeedLimit::MIN..=SpeedLimit::MAX, SpeedLimit::MAX + 1..=u64::MAX]) {
            let expected = match bytes {
                ..SpeedLimit::MIN => Err(LimitProblem::TooLow),
                SpeedLimit::MIN..=SpeedLimit::MAX => Ok(bytes),
                _ => Err(LimitProblem::TooHigh),
            };
            prop_assert_eq!(SpeedLimit::new(bytes).map(u64::from), expected);
            let decoded = serde_json::from_value::<SpeedLimit>(bytes.into());
            prop_assert_eq!(decoded.ok().map(u64::from), expected.ok());
        }
    }
}
