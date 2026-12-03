//! The settings machine over every state × event and state × world (the tables), and over
//! generated sequences checked against the same rows.

use std::num::NonZeroU16;

use machine::{DecideRow, Every, Row, decide_table, every, sequences, table};
use proptest::prelude::*;
use proto::Direction;

use super::*;

type M = SettingsMachine;

fn p(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap()
}

fn folder(path: &str) -> AbsolutePath {
    AbsolutePath::new(path).unwrap()
}

fn limit(bytes_per_sec: u64) -> SpeedLimit {
    SpeedLimit::new(bytes_per_sec).unwrap()
}

/// A fresh data dir's, as the first start picked its port.
fn plain() -> Settings {
    Settings { listen_port: ListenPort::Picked(p(51413)), ..Settings::default() }
}

/// Every setting other than the defaults.
fn custom() -> Settings {
    Settings {
        listen_port: ListenPort::Pinned(p(6881)),
        upnp: false,
        default_destination: Some(folder("/films")),
        keep_awake: true,
        speed_limits: SpeedLimits { download: Some(limit(SpeedLimit::MIN)), upload: None },
        seeding: SeedingLimits { ratio: Some(Ratio::new(150).unwrap()), time: None },
    }
}

/// `settings` with the changes `names` made, each from the settings as they were.
fn with_changes(settings: Settings, names: impl IntoIterator<Item = SettingName>) -> State {
    let mut state = State::new(settings.clone(), 1);
    for (i, name) in names.into_iter().enumerate() {
        state.changes.push(name, Some(i as u64), restored(name, &settings, &plain()));
    }
    state
}

every!(Settings {
    Settings { .. } => [
        Settings::default(),
        plain(),
        custom(),
        Settings { keep_awake: true, ..plain() },
        Settings { upnp: false, ..plain() },
        Settings { listen_port: ListenPort::Pinned(p(51413)), ..plain() },
        Settings { speed_limits: custom().speed_limits, ..plain() },
        Settings { seeding: custom().seeding, ..plain() },
        Settings { default_destination: custom().default_destination, ..plain() },
    ],
});

every!(State {
    State { .. } => [
        State::new(plain(), 1),
        State::new(Settings::default(), 1),
        with_changes(custom(), [SettingName::Upnp]),
        with_changes(custom(), [SettingName::DefaultDestination, SettingName::ListenPort]),
        // Full: the next change drops the oldest.
        with_changes(custom(), (0..SettingChange::KEPT).map(|i| SettingName::ALL[i % SettingName::ALL.len()])),
    ],
});

fn set(setting: Setting) -> Event {
    Event::Command(Command::Set { setting, by: Some(7), unreachable: None })
}

every!(Event {
    Event::Command(Command::Set { .. }) => [
        set(Setting::DefaultDestination(Some(folder("/music")))),
        set(Setting::DefaultDestination(Some(folder("/films")))),
        Event::Command(Command::Set {
            setting: Setting::DefaultDestination(Some(folder("/Volumes/MyDisk"))),
            by: None,
            unreachable: Some(Unavailable::DriveNotConnected { name: "MyDisk".into() }),
        }),
        set(Setting::DefaultDestination(None)),
        set(Setting::ListenPort(Some(p(6881)))),
        set(Setting::ListenPort(Some(p(7000)))),
        set(Setting::ListenPort(None)),
        set(Setting::Upnp(Some(true))),
        set(Setting::Upnp(Some(false))),
        set(Setting::Upnp(None)),
        set(Setting::KeepAwake(Some(true))),
        set(Setting::KeepAwake(None)),
        set(Setting::SpeedLimit { direction: Direction::Download, bytes_per_sec: Some(SpeedLimit::MIN) }),
        set(Setting::SpeedLimit { direction: Direction::Download, bytes_per_sec: Some(0) }),
        set(Setting::SpeedLimit { direction: Direction::Upload, bytes_per_sec: Some(SpeedLimit::MAX + 1) }),
        set(Setting::SpeedLimit { direction: Direction::Upload, bytes_per_sec: Some(SpeedLimit::MAX) }),
        set(Setting::SpeedLimit { direction: Direction::Download, bytes_per_sec: None }),
        set(Setting::StopSeeding { at: SeedingLimit::Ratio, value: Some(150) }),
        set(Setting::StopSeeding { at: SeedingLimit::Ratio, value: Some(0) }),
        set(Setting::StopSeeding { at: SeedingLimit::Time, value: Some(60) }),
        set(Setting::StopSeeding { at: SeedingLimit::Time, value: Some(SeedTime::MAX_MINUTES + 1) }),
        set(Setting::StopSeeding { at: SeedingLimit::Time, value: None }),
    ],
    Event::Command(Command::Undo) => [Event::Command(Command::Undo)],
    Event::Observed(Observed::Started(_)) => [true, false].map(|free| Event::Observed(Observed::Started(port::Observed::Starting { free, fresh: p(50000) }))),
});

/// Whether `setting`'s value is out of range for its kind.
fn out_of_range(setting: &Setting) -> bool {
    match setting {
        Setting::SpeedLimit { bytes_per_sec: Some(b), .. } => SpeedLimit::new(*b).is_err(),
        Setting::StopSeeding { at: SeedingLimit::Ratio, value: Some(v) } => Ratio::new(*v).is_err(),
        Setting::StopSeeding { at: SeedingLimit::Time, value: Some(v) } => SeedTime::new(*v).is_err(),
        _ => false,
    }
}

/// Whether `now` holds the value `setting` gives, from `before`: what each kind's `None` is, and
/// the port as set or unset.
fn holds(setting: &Setting, before: &Settings, now: &Settings) -> bool {
    match setting {
        Setting::DefaultDestination(folder) => now.default_destination == *folder,
        Setting::ListenPort(Some(port)) => now.listen_port == ListenPort::Pinned(*port),
        Setting::ListenPort(None) => {
            now.listen_port.port() == before.listen_port.port() && !matches!(now.listen_port, ListenPort::Pinned(_))
        }
        Setting::Upnp(on) => now.upnp == on.unwrap_or(true),
        Setting::KeepAwake(on) => now.keep_awake == on.unwrap_or(false),
        Setting::SpeedLimit { direction, bytes_per_sec } => {
            now.speed_limits.get(*direction).map(|l| u64::from(l.bytes_per_sec().get())) == *bytes_per_sec
        }
        Setting::StopSeeding { at: SeedingLimit::Ratio, value } => now.seeding.ratio.map(Ratio::hundredths) == *value,
        Setting::StopSeeding { at: SeedingLimit::Time, value } => now.seeding.time.map(SeedTime::minutes) == *value,
    }
}

/// The changes listed, and what each one's setting was, oldest first.
fn kept(changes: &Changes<Settings>) -> Vec<(SettingChange, Settings)> {
    changes.kept.iter().cloned().collect()
}

fn decide_rows() -> Vec<DecideRow<M>> {
    vec![
        Row {
            says: "a limit out of range is refused, saying which and why",
            when: |_, e| matches!(e, Event::Command(Command::Set { setting, .. }) if out_of_range(setting)),
            then: |_, e, out| match (e, out) {
                (
                    Event::Command(Command::Set { setting: Setting::SpeedLimit { direction, .. }, .. }),
                    Err(Refusal::SpeedLimit { direction: d, .. }),
                ) => d == direction,
                (
                    Event::Command(Command::Set { setting: Setting::StopSeeding { at, .. }, .. }),
                    Err(Refusal::StopSeeding { at: a, .. }),
                ) => a == at,
                _ => false,
            },
        },
        Row {
            says: "a folder that can't be reached is refused, saying why",
            when: |_, e| {
                matches!(e, Event::Command(Command::Set { setting: Setting::DefaultDestination(Some(_)), unreachable: Some(_), .. }))
            },
            then: |_, e, out| match (e, out) {
                (Event::Command(Command::Set { unreachable: Some(why), .. }), Err(Refusal::DefaultDestination { reason })) => reason == why,
                _ => false,
            },
        },
        Row {
            says: "a setting taken holds its value, the rest as they were; a new value is the newest change, by its client, with the settings before it",
            when: |_, e| match e {
                Event::Command(Command::Set { setting: Setting::DefaultDestination(Some(_)), unreachable: Some(_), .. }) => false,
                Event::Command(Command::Set { setting, .. }) => !out_of_range(setting),
                Event::Command(Command::Undo) | Event::Observed(_) => false,
            },
            then: |s, e, out| {
                let (Event::Command(Command::Set { setting, by, .. }), Ok(out)) = (e, out) else { return false };
                let name = setting.name();
                let rest_kept = restored(name, &out.settings, &s.settings) == s.settings;
                let mut before = kept(&s.changes);
                if out.settings != s.settings {
                    before.push((SettingChange { seq: s.changes.next, name, by: *by }, s.settings.clone()));
                    if before.len() > SettingChange::KEPT {
                        before.remove(0);
                    }
                }
                holds(setting, &s.settings, &out.settings) && rest_kept && kept(&out.changes) == before
            },
        },
        Row {
            says: "an undo with no change kept is refused",
            when: |s, e| matches!(e, Event::Command(Command::Undo)) && s.changes.kept.is_empty(),
            then: |_, _, out| *out == Err(Refusal::NothingToUndo),
        },
        Row {
            says: "an undo takes the newest change off, its setting as it was before it, the rest as they are",
            when: |s, e| matches!(e, Event::Command(Command::Undo)) && !s.changes.kept.is_empty(),
            then: |s, _, out| {
                let Ok(out) = out else { return false };
                let mut left = kept(&s.changes);
                let Some((change, was)) = left.pop() else { return false };
                kept(&out.changes) == left
                    && restored(change.name, &was, &out.settings) == was
                    && restored(change.name, &out.settings, &s.settings) == s.settings
            },
        },
        Row {
            says: "a start decides the port as the port's machine does, and nothing else",
            when: |_, e| matches!(e, Event::Observed(_)),
            then: |s, e, out| {
                let (Event::Observed(Observed::Started(started)), Ok(out)) = (e, out) else { return false };
                let Ok(port) = port::decide(&s.settings.listen_port, &port::Event::Observed(*started));
                out.settings == Settings { listen_port: port, ..s.settings.clone() } && out.changes == s.changes
            },
        },
    ]
}

fn decide_always() -> Vec<DecideRow<M>> {
    vec![Row::always("only an undo takes a change off, and every change's seq is larger than any before", |s, e, out| {
        let Ok(out) = out else { return true };
        let newest = |c: &Changes<Settings>| c.newest().map(|c| c.seq);
        match e {
            Event::Command(Command::Undo) => true,
            Event::Command(Command::Set { .. }) | Event::Observed(_) => newest(&out.changes) >= newest(&s.changes),
        }
    })]
}

#[test]
fn decide_follows_the_table() {
    decide_table::<M>(&decide_rows(), &decide_always());
}

#[test]
fn every_sequence_follows_the_table() {
    sequences::<M>(State::every(), 40, &decide_rows(), &decide_always());
}

/// Whether the world has the settings' keeping awake, listener and UPnP.
fn runs_the_listener(s: &State, w: &Settings) -> bool {
    s.settings.keep_awake == w.keep_awake && s.settings.listen_port == w.listen_port && s.settings.upnp == w.upnp
}

#[test]
fn next_follows_the_table() {
    type R = Row<State, Settings, Option<Do>>;
    let rows: Vec<R> = vec![
        Row { says: "the world runs with the settings: nothing to do", when: |s, w| s.settings == *w, then: |_, _, d| d.is_none() },
        Row {
            says: "keeping awake is told first",
            when: |s, w| s.settings.keep_awake != w.keep_awake,
            then: |s, _, d| *d == Some(Do::KeepAwake(s.settings.keep_awake)),
        },
        Row {
            says: "a new listener or UPnP starts the engine again",
            when: |s, w| s.settings.keep_awake == w.keep_awake && !runs_the_listener(s, w),
            then: |_, _, d| *d == Some(Do::Restart),
        },
        Row {
            says: "then the running engine is told the speed limits",
            when: |s, w| runs_the_listener(s, w) && s.settings.speed_limits != w.speed_limits,
            then: |s, _, d| *d == Some(Do::SetLimits(s.settings.speed_limits)),
        },
        Row {
            says: "then the seeding limits",
            when: |s, w| runs_the_listener(s, w) && s.settings.speed_limits == w.speed_limits && s.settings.seeding != w.seeding,
            then: |s, _, d| *d == Some(Do::SetSeeding(s.settings.seeding)),
        },
        Row {
            says: "then the default folder",
            when: |s, w| {
                runs_the_listener(s, w)
                    && (s.settings.speed_limits, s.settings.seeding) == (w.speed_limits, w.seeding)
                    && s.settings.default_destination != w.default_destination
            },
            then: |s, _, d| *d == Some(Do::SetDefaultDestination(s.settings.default_destination.clone())),
        },
    ];
    table(next, &rows, &[]);
}

/// Carried out, one [`Do`] after another, the world runs with the settings, each Do once.
#[test]
fn carrying_out_what_next_says_makes_the_world_run_with_the_settings() {
    for state in State::every() {
        for start in Settings::every() {
            let mut world = start.clone();
            let mut done = Vec::new();
            while let Some(todo) = next(&state, &world) {
                assert!(!done.contains(&todo), "{todo:?} twice, from {start:?} to {state:?}");
                world = carried_out(&world, &todo, &state);
                done.push(todo);
            }
            assert_eq!(world, state.settings, "from {start:?}, after {done:?}");
        }
    }
}

proptest! {
    /// Changes come off newest first, each with what it was given; past the last 20 the
    /// oldest are gone; every change's `seq` is larger than any before.
    #[test]
    fn the_newest_comes_off_first_and_only_the_last_twenty_are_kept(ops in proptest::collection::vec(any::<bool>(), 0..60)) {
        let mut changes = Changes::new(1_000);
        let mut model: Vec<u64> = Vec::new();
        let mut last = None;
        for (i, push) in ops.into_iter().enumerate() {
            if push {
                let change = changes.push(SettingName::ALL[i % 8], Some(i as u64), i as u64);
                prop_assert!(last.is_none_or(|l| change.seq > l), "seq grows");
                last = Some(change.seq);
                model.push(i as u64);
                if model.len() > SettingChange::KEPT {
                    model.remove(0);
                }
            } else {
                let taken = changes.take_newest().map(|(change, was)| (change.by, was));
                let expected = model.pop().map(|i| (Some(i), i));
                prop_assert_eq!(taken, expected);
            }
            prop_assert_eq!(changes.listed().iter().map(|c| c.by.unwrap()).collect::<Vec<_>>(), model.clone());
        }
    }
}
