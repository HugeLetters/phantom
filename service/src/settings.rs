//! Service settings persisted as `settings.json` in the data dir. Settings are the defaults plus
//! whatever the file overrides: a setting that is missing, or invalid, has its default, so files
//! from older versions load ([`proto::tolerant`]). The ones reset are reported, and the bad file
//! is kept as `settings.invalid.json`. What a change does is [`settings_changes`]'s, the
//! machine the GUI's fake runs too; this is where they're kept, and the port probed at a start.
//! One [`actor`] owns them.

pub mod actor;

use std::net::TcpListener;
use std::num::NonZeroU16;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use proto::files;
use proto::tolerant::{self, Decoded};
use proto::{AbsolutePath, Ratio, SeedTime, SeedingLimits, SpeedLimit, SpeedLimits};
use serde::{Deserialize, Serialize};
pub use settings_changes::Settings;
use settings_changes::port::{self, Do, Event, Observed, State as ListenPort};
use tracing::{info, warn};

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
const INTERNAL: [&str; 1] = ["listen_port_pinned"];

/// The settings in `dir`, and the names of those reset. A file with resets is repaired: the
/// settings are written over it, after a copy of it is kept.
pub fn load(dir: &Path) -> Result<Decoded<Settings>> {
    let Decoded { value, reset } = files::repair::<File>(&path(dir), |bytes| tolerant::decode(bytes, &INTERNAL))?;
    if !reset.is_empty() {
        warn!(?reset, "invalid settings reset to their defaults, the file is kept as settings.invalid.json");
    }
    Ok(Decoded { value: value.into(), reset })
}

pub fn save(settings: &Settings, dir: &Path) -> Result<()> {
    std::fs::write(path(dir), serde_json::to_vec_pretty(&File::from(settings.clone()))?)?;
    Ok(())
}

/// Saves `settings` with the port a start just picked, once its engine is up. One that can't be
/// saved is logged and kept in memory: the engine runs on it, and the next start picks again.
pub fn keep_port(settings: &Settings, dir: &Path) {
    if let Err(e) = save(settings, dir) {
        warn!(error = %format!("{e:#}"), port = ?settings.listen_port, "can't save the listen port picked");
    }
}

/// What a start listens on ([`start_listening`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listening {
    /// The port the engine listens on.
    pub on: NonZeroU16,
    /// The port setting as clients see it.
    pub sent: proto::ListenPort,
    /// The port setting after the start: a port newly picked, kept once the engine is up.
    pub setting: ListenPort,
}

/// What a start with the port setting `listen_port` listens on, decided by the [`port`] machine
/// from whether the port is free. Nothing is saved: a port newly picked is kept by the caller,
/// once the engine has started on it.
// Port policy: a random port is picked once and kept, so a forward the user set up by hand on
// their router keeps working across restarts. A port the user set (pinned) is never changed. UPnP
// is on by default, as in Transmission and qBittorrent, so most routers forward the port without
// the user doing anything.
pub fn start_listening(listen_port: ListenPort) -> Result<Listening> {
    let free = listen_port.port().is_some_and(port_is_free);
    let observed = Observed::Starting { free, fresh: random_free_port()? };
    let Ok(decided) = port::decide(&listen_port, &Event::Observed(observed));
    if decided != listen_port {
        info!(old = ?listen_port, new = ?decided, "picked a listen port");
    }
    let sent = decided.sent().context("no listen port after a start")?;
    let on = match port::next(&decided, &observed).context("no listen port after a start")? {
        Do::Listen(on) => on,
        Do::ListenTemporarily(on) => {
            warn!(pinned = ?decided, temporary = on, "pinned listen port is taken, using a temporary one");
            on
        }
    };
    Ok(Listening { on, sent, setting: decided })
}

fn path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

// librqbit listens on [::] (IPv4 and IPv6; 0.0.0.0 where IPv6 is off), so check the same address.
fn port_is_free(port: NonZeroU16) -> bool {
    TcpListener::bind((crate::platform::any_address(), port.get())).is_ok()
}

/// Lets the OS pick a free port from its ephemeral range (49152-65535 on macOS).
fn random_free_port() -> Result<NonZeroU16> {
    let port = TcpListener::bind((crate::platform::any_address(), 0))?.local_addr()?.port();
    NonZeroU16::new(port).context("the OS gave port 0")
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn listen_port() -> impl Strategy<Value = ListenPort> {
        let port = || (1..=u16::MAX).prop_map(|p| NonZeroU16::new(p).unwrap());
        prop_oneof![Just(ListenPort::Unpicked), port().prop_map(ListenPort::Picked), port().prop_map(ListenPort::Pinned)]
    }

    fn settings() -> impl Strategy<Value = Settings> {
        let limit = || proptest::option::of((SpeedLimit::MIN..=SpeedLimit::MAX).prop_map(|b| SpeedLimit::new(b).unwrap()));
        let speed_limits = (limit(), limit()).prop_map(|(download, upload)| SpeedLimits { download, upload });
        let ratio = proptest::option::of((1..=Ratio::MAX_HUNDREDTHS).prop_map(|h| Ratio::new(h).unwrap()));
        let time = proptest::option::of((1..=SeedTime::MAX_MINUTES).prop_map(|m| SeedTime::new(m).unwrap()));
        let seeding = (ratio, time).prop_map(|(ratio, time)| SeedingLimits { ratio, time });
        (listen_port(), any::<bool>(), proptest::option::of("/[a-z]{1,8}(/[a-z]{1,8}){0,3}"), any::<bool>(), speed_limits, seeding)
            .prop_map(|(listen_port, upnp, folder, keep_awake, speed_limits, seeding)| Settings {
                listen_port,
                upnp,
                default_destination: folder.map(|f| AbsolutePath::new(f).unwrap()),
                keep_awake,
                speed_limits,
                seeding,
            })
    }

    /// Held for a whole case by every process running it, as its port is let go and checked: a
    /// case in another worktree or `cargo test` run would otherwise pick that same port from the
    /// same range, and take it, in between (#161).
    fn ports_lock() -> std::fs::File {
        let lock = std::fs::File::create(std::env::temp_dir().join("phantom-settings-test-ports.lock")).unwrap();
        lock.lock().unwrap();
        lock
    }

    /// A free port, held, from outside the range the OS gives connections their own ports from
    /// (49152-65535 on macOS): once let go, one from there can be taken by any connection made
    /// meanwhile, in this process or another, before the start under test binds it.
    fn outside_ephemeral() -> (TcpListener, NonZeroU16) {
        loop {
            let port = 30_000 + rand_port_offset();
            if let Ok(holder) = TcpListener::bind((crate::platform::any_address(), port)) {
                return (holder, NonZeroU16::new(port).unwrap());
            }
        }
    }

    /// 0..10000, different on every call.
    fn rand_port_offset() -> u16 {
        use std::hash::{BuildHasher, RandomState};
        (RandomState::new().hash_one(std::time::Instant::now()) % 10_000) as u16
    }

    /// `settings.json` byte for byte as builds before #771 wrote it, the format then in the shared
    /// settings rules: it loads as these settings, and they're saved as these bytes.
    #[test]
    fn the_file_is_as_builds_before_wrote_it() {
        let written = r#"{
  "listen_port": 51413,
  "listen_port_pinned": true,
  "upnp": false,
  "default_destination": "/Volumes/Media",
  "keep_awake": true,
  "download_limit": 1048576,
  "upload_limit": null,
  "seed_ratio": 150,
  "seed_time": 90
}"#;
        let settings = Settings {
            listen_port: ListenPort::Pinned(NonZeroU16::new(51413).unwrap()),
            upnp: false,
            default_destination: Some(AbsolutePath::new("/Volumes/Media").unwrap()),
            keep_awake: true,
            speed_limits: SpeedLimits { download: Some(SpeedLimit::new(1048576).unwrap()), upload: None },
            seeding: SeedingLimits { ratio: Some(Ratio::new(150).unwrap()), time: Some(SeedTime::new(90).unwrap()) },
        };
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(path(dir.path()), written).unwrap();
        assert_eq!(load(dir.path()).unwrap(), Decoded { value: settings.clone(), reset: vec![] });
        let other = tempfile::tempdir().unwrap();
        save(&settings, other.path()).unwrap();
        assert_eq!(std::fs::read_to_string(path(other.path())).unwrap(), written);
    }

    proptest! {
        #[test]
        fn saved_settings_load_back_as_they_were(settings in settings()) {
            let dir = tempfile::tempdir().unwrap();
            save(&settings, dir.path()).unwrap();
            prop_assert_eq!(load(dir.path()).unwrap(), Decoded { value: settings, reset: vec![] });
        }

        #[test]
        fn an_invalid_internal_field_is_reset_silently(settings in settings()) {
            let dir = tempfile::tempdir().unwrap();
            let mut file = serde_json::to_value(File::from(settings.clone())).unwrap();
            file["listen_port_pinned"] = "yes".into();
            std::fs::write(path(dir.path()), serde_json::to_vec(&file).unwrap()).unwrap();
            let loaded = load(dir.path()).unwrap();
            let listen_port = settings.listen_port.port().map_or(ListenPort::Unpicked, ListenPort::Picked);
            prop_assert_eq!(loaded, Decoded { value: Settings { listen_port, ..settings }, reset: vec![] });
            prop_assert!(!files::invalid_copy(&path(dir.path())).exists());
        }

        /// Files from before `ListenPort`, which stored any pair, load: 0 is unpicked.
        #[test]
        fn the_two_port_fields_load_as_a_listen_port(port in any::<u16>(), pinned in any::<bool>()) {
            let file = serde_json::json!({ "listen_port": port, "listen_port_pinned": pinned });
            let loaded = tolerant::decode::<File>(&serde_json::to_vec(&file).unwrap(), &INTERNAL);
            let expected = match NonZeroU16::new(port) {
                None => ListenPort::Unpicked,
                Some(port) if pinned => ListenPort::Pinned(port),
                Some(port) => ListenPort::Picked(port),
            };
            prop_assert_eq!(Settings::from(loaded.value).listen_port, expected);
            prop_assert!(loaded.reset.is_empty());
        }

        /// A start against real sockets: the port it listens on is the state's when free; a picked
        /// port that's taken is replaced, a pinned one kept.
        #[test]
        fn a_start_listens_where_the_machine_says(listen_port in listen_port(), taken in any::<bool>()) {
            let _ports = ports_lock();
            let _no_spawns = crate::spawn_lock::rebinding();
            // A port that's free, held while `taken`.
            let (holder, free) = outside_ephemeral();
            let _held = taken.then_some(holder);
            let listen_port = match listen_port {
                ListenPort::Unpicked => ListenPort::Unpicked,
                ListenPort::Picked(_) => ListenPort::Picked(free),
                ListenPort::Pinned(_) => ListenPort::Pinned(free),
            };
            let Listening { on: port, setting, .. } = start_listening(listen_port).unwrap();
            match listen_port {
                ListenPort::Unpicked => prop_assert_eq!(setting, ListenPort::Picked(port)),
                ListenPort::Picked(p) if !taken => prop_assert_eq!((setting, port), (ListenPort::Picked(p), p)),
                ListenPort::Picked(p) => {
                    prop_assert_eq!(setting, ListenPort::Picked(port));
                    prop_assert_ne!(port, p);
                }
                ListenPort::Pinned(p) if !taken => prop_assert_eq!((setting, port), (listen_port, p)),
                ListenPort::Pinned(p) => {
                    prop_assert_eq!(setting, listen_port);
                    prop_assert_ne!(port, p);
                }
            }
        }

        #[test]
        fn an_invalid_setting_is_reset_the_rest_kept_and_the_file_repaired(settings in settings(), bad in "[a-z ]{1,8}") {
            let dir = tempfile::tempdir().unwrap();
            let mut file = serde_json::to_value(File::from(settings.clone())).unwrap();
            file["upnp"] = bad.clone().into();
            let original = serde_json::to_vec(&file).unwrap();
            std::fs::write(path(dir.path()), &original).unwrap();
            let loaded = load(dir.path()).unwrap();
            prop_assert_eq!(loaded.reset, vec!["upnp"]);
            prop_assert_eq!(loaded.value, Settings { upnp: Settings::default().upnp, ..settings });
            prop_assert_eq!(std::fs::read(files::invalid_copy(&path(dir.path()))).unwrap(), original);
            prop_assert!(load(dir.path()).unwrap().reset.is_empty(), "the file was repaired");
        }

        /// A limit in the file that isn't one (0, below the least, above the most) is reset to
        /// unlimited and reported; the rest is kept.
        #[test]
        fn a_limit_out_of_range_in_the_file_is_reset(settings in settings(), bad in prop_oneof![0..SpeedLimit::MIN, SpeedLimit::MAX + 1..u64::MAX], upload in any::<bool>()) {
            let dir = tempfile::tempdir().unwrap();
            let name = if upload { "upload_limit" } else { "download_limit" };
            let mut file = serde_json::to_value(File::from(settings.clone())).unwrap();
            file[name] = bad.into();
            std::fs::write(path(dir.path()), serde_json::to_vec(&file).unwrap()).unwrap();
            let loaded = load(dir.path()).unwrap();
            let mut expected = settings.clone();
            expected.speed_limits.set(if upload { proto::Direction::Upload } else { proto::Direction::Download }, None);
            prop_assert_eq!(loaded, Decoded { value: expected, reset: vec![name.to_owned()] });
        }

        /// A file from before the setting has it off, its default, and reports nothing.
        #[test]
        fn a_file_without_keep_awake_has_it_off(settings in settings()) {
            let dir = tempfile::tempdir().unwrap();
            let mut file = serde_json::to_value(File::from(settings.clone())).unwrap();
            file.as_object_mut().unwrap().remove("keep_awake");
            std::fs::write(path(dir.path()), serde_json::to_vec(&file).unwrap()).unwrap();
            prop_assert_eq!(load(dir.path()).unwrap(), Decoded { value: Settings { keep_awake: false, ..settings }, reset: vec![] });
        }
    }
}
