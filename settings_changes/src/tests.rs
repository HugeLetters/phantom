//! The settings machine over every state × event and state × world (the tables), and over
//! generated sequences checked against the same rows.

use std::num::NonZeroU16;

use machine::{DecideRow, Every, Row, decide_table, every, sequences, table};
use proptest::prelude::*;
use proto::{Direction, Ratio, SeedTime, SpeedLimit};

use super::*;

type M = SettingsMachine;

fn p(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap()
}

fn folder(path: &str) -> AbsolutePath {
    proto::platform::test_path(path)
}

fn limit(bytes_per_sec: u64) -> SpeedLimit {
    SpeedLimit::new(bytes_per_sec).unwrap()
}

fn ratio(hundredths: u64) -> Ratio {
    Ratio::new(hundredths).unwrap()
}

fn minutes(minutes: u64) -> SeedTime {
    SeedTime::new(minutes).unwrap()
}

/// A fresh data dir's, as the first start picked its port.
fn plain() -> Settings {
    Settings { listen_port: Some(ListenPort::Picked(p(51413))), ..Settings::default() }
}

/// Every setting other than the defaults.
fn custom() -> Settings {
    Settings {
        listen_port: Some(ListenPort::Pinned(p(6881))),
        upnp: false,
        default_destination: Some(folder("/films")),
        start_new_torrents: false,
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
        Settings { start_new_torrents: false, ..plain() },
        Settings { upnp: false, ..plain() },
        Settings { listen_port: Some(ListenPort::Pinned(p(51413))), ..plain() },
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
        set(Setting::StartNewTorrents(Some(false))),
        set(Setting::StartNewTorrents(None)),
        set(Setting::KeepAwake(Some(true))),
        set(Setting::KeepAwake(None)),
        set(Setting::SpeedLimit { direction: Direction::Download, limit: Some(limit(SpeedLimit::MIN)) }),
        set(Setting::SpeedLimit { direction: Direction::Upload, limit: Some(limit(SpeedLimit::MAX)) }),
        set(Setting::SpeedLimit { direction: Direction::Download, limit: None }),
        set(Setting::SeedRatio(Some(ratio(150)))),
        set(Setting::SeedRatio(Some(ratio(Ratio::MAX_HUNDREDTHS)))),
        set(Setting::SeedTime(Some(minutes(60)))),
        set(Setting::SeedTime(Some(minutes(SeedTime::MAX_MINUTES)))),
        set(Setting::SeedTime(None)),
    ],
    Event::Command(Command::Undo) => [Event::Command(Command::Undo)],
    Event::Observed(Observed::Started(_)) => [ListenPort::Picked(p(50000)), ListenPort::Pinned(p(6881))].map(|port| Event::Observed(Observed::Started(port))),
});

/// Whether `now` holds the value `setting` gives, from `before`: what each kind's `None` is, and
/// the port as set or unset.
fn holds(setting: &Setting, before: &Settings, now: &Settings) -> bool {
    match setting {
        Setting::DefaultDestination(folder) => now.default_destination == *folder,
        Setting::ListenPort(Some(port)) => now.listen_port == Some(ListenPort::Pinned(*port)),
        Setting::ListenPort(None) => {
            now.listen_port.map(ListenPort::port) == before.listen_port.map(ListenPort::port)
                && !matches!(now.listen_port, Some(ListenPort::Pinned(_)))
        }
        Setting::Upnp(on) => now.upnp == on.unwrap_or(true),
        Setting::StartNewTorrents(on) => now.start_new_torrents == on.unwrap_or(true),
        Setting::KeepAwake(on) => now.keep_awake == on.unwrap_or(false),
        Setting::SpeedLimit { direction, limit } => now.speed_limits.get(*direction) == *limit,
        Setting::SeedRatio(ratio) => now.seeding.ratio == *ratio,
        Setting::SeedTime(time) => now.seeding.time == *time,
    }
}

/// The changes listed, and what each one's setting was, oldest first.
fn kept(changes: &Changes<Settings>) -> Vec<(SettingChange, Settings)> {
    changes.kept.iter().cloned().collect()
}

fn decide_rows() -> Vec<DecideRow<M>> {
    vec![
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
                Event::Command(Command::Set { .. }) => true,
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
            says: "a start's port is the setting, and nothing else changes",
            when: |_, e| matches!(e, Event::Observed(_)),
            then: |s, e, out| {
                let (Event::Observed(Observed::Started(port)), Ok(out)) = (e, out) else { return false };
                out.settings == Settings { listen_port: Some(*port), ..s.settings.clone() } && out.changes == s.changes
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

/// The settings the world was last told, and the port the engine listens on.
#[derive(Debug, Clone)]
pub struct Told {
    pub settings: Settings,
    pub on: NonZeroU16,
}

every!(Told {
    // The ports the settings name, and a temporary one.
    Told { .. } => Settings::every()
        .into_iter()
        .flat_map(|settings| [51413, 6881, 50000].map(|on| Told { settings: settings.clone(), on: p(on) })),
});

/// Whether the engine listens where the settings say: told that very port setting, or on its number.
fn listens(s: &State, w: &Told) -> bool {
    s.settings.listen_port == w.settings.listen_port
        || matches!(s.settings.listen_port, Some(ListenPort::Picked(port) | ListenPort::Pinned(port)) if port == w.on)
}

/// Whether the world has the settings' keeping awake, listener and UPnP.
fn runs_the_listener(s: &State, w: &Told) -> bool {
    s.settings.keep_awake == w.settings.keep_awake && listens(s, w) && s.settings.upnp == w.settings.upnp
}

#[test]
fn next_follows_the_table() {
    type R = Row<State, Told, Option<Do>>;
    let rows: Vec<R> = vec![
        Row {
            says: "the world runs with the settings, whether the port in use is picked or pinned, and new torrents start or not: nothing to do",
            when: |s, w| {
                let Settings { listen_port, start_new_torrents, .. } = s.settings;
                Settings { listen_port, start_new_torrents, ..w.settings.clone() } == s.settings && listens(s, w)
            },
            then: |_, _, d| d.is_none(),
        },
        Row {
            says: "keeping awake is told first",
            when: |s, w| s.settings.keep_awake != w.settings.keep_awake,
            then: |s, _, d| *d == Some(Do::KeepAwake(s.settings.keep_awake)),
        },
        Row {
            says: "a new port the engine doesn't listen on, or UPnP, starts the engine again",
            when: |s, w| s.settings.keep_awake == w.settings.keep_awake && !runs_the_listener(s, w),
            then: |_, _, d| *d == Some(Do::Restart),
        },
        Row {
            says: "then the running engine is told the speed limits",
            when: |s, w| runs_the_listener(s, w) && s.settings.speed_limits != w.settings.speed_limits,
            then: |s, _, d| *d == Some(Do::SetLimits(s.settings.speed_limits)),
        },
        Row {
            says: "then the seeding limits",
            when: |s, w| {
                runs_the_listener(s, w) && s.settings.speed_limits == w.settings.speed_limits && s.settings.seeding != w.settings.seeding
            },
            then: |s, _, d| *d == Some(Do::SetSeeding(s.settings.seeding)),
        },
        Row {
            says: "then the default folder",
            when: |s, w| {
                runs_the_listener(s, w)
                    && (s.settings.speed_limits, s.settings.seeding) == (w.settings.speed_limits, w.settings.seeding)
                    && s.settings.default_destination != w.settings.default_destination
            },
            then: |s, _, d| *d == Some(Do::SetDefaultDestination(s.settings.default_destination.clone())),
        },
    ];
    table(<M as machine::Machine>::next, &rows, &[]);
}

/// A set answers the change it made, the newest listed, and none for the value the setting has; an
/// undo answers the change it took back. One refused leaves the state as it was.
#[test]
fn a_set_and_an_undo_answer_their_change() {
    let mut state = State::new(plain(), 1);
    let look = |_: &AbsolutePath| Some(Unavailable::DriveNotConnected { name: "MyDisk".into() });
    let upnp = SettingChange { seq: 1, name: SettingName::Upnp, by: Some(7) };
    assert_eq!(state.set(Setting::Upnp(Some(false)), Some(7), look), Ok(Some(upnp.clone())));
    assert_eq!(state.set(Setting::Upnp(Some(false)), Some(8), look), Ok(None), "the value it has");
    let awake = SettingChange { seq: 2, name: SettingName::KeepAwake, by: None };
    assert_eq!(state.set(Setting::KeepAwake(Some(true)), None, look), Ok(Some(awake.clone())));
    let before = state.clone();
    let refused = state.set(Setting::DefaultDestination(Some(folder("/Volumes/MyDisk"))), None, look);
    assert!(matches!(refused, Err(Refusal::DefaultDestination { .. })), "{refused:?}");
    assert_eq!(state, before);
    assert_eq!([state.undo(), state.undo()], [Ok(awake), Ok(upnp)], "newest first");
    assert_eq!(state.settings, plain());
    assert_eq!(state.undo(), Err(Refusal::NothingToUndo));
}

/// Clients see the port setting saved while it's the port in use, and the one the engine was
/// started with while it isn't: a pinned one taken, or a restart still to come.
#[test]
fn clients_see_the_port_the_engine_runs_with() {
    let [picked, pinned] = [ListenPort::Picked(p(6881)), ListenPort::Pinned(p(6881))];
    let rows = [
        (picked, picked, 6881, picked),
        (pinned, picked, 6881, pinned),
        (pinned, pinned, 50000, pinned),
        (ListenPort::Pinned(p(7000)), picked, 6881, picked),
    ];
    let missing = Some(Unavailable::FolderMissing { path: folder("/films") });
    for (saved, started, on, seen) in rows {
        let settings = Settings { listen_port: Some(saved), ..custom() };
        let clients = settings.for_clients(Listening { port: started, on: p(on) }, missing.clone());
        let expected = proto::Settings {
            default_destination: Some(folder("/films")),
            default_destination_unavailable: missing.clone(),
            listen_port: seen,
            listening_on: p(on),
            upnp: false,
            start_new_torrents: false,
            keep_awake: true,
            speed_limits: custom().speed_limits,
            seeding: custom().seeding,
        };
        assert_eq!(clients, expected, "saved {saved:?}, started with {started:?}, on {on}");
    }
}

/// The port in use, set to be kept or pinned: nothing to do. With a pinned one taken, so the engine
/// listens on another, picking the port again restarts it (#1359).
#[test]
fn a_restart_is_only_to_listen_elsewhere() {
    let [picked, pinned] = [ListenPort::Picked, ListenPort::Pinned].map(|port| Settings { listen_port: Some(port(p(6881))), ..plain() });
    let says = |to: &Settings, told: &Settings, on| next(&State::new(to.clone(), 1), told, p(on));
    assert_eq!(says(&pinned, &picked, 6881), None);
    assert_eq!(says(&picked, &pinned, 6881), None);
    assert_eq!(says(&pinned, &pinned, 50000), None, "taken, and nothing changed");
    assert_eq!(says(&picked, &pinned, 50000), Some(Do::Restart), "taken, and picked again");
    assert_eq!(says(&pinned, &plain(), 51413), Some(Do::Restart), "another port");
}

/// An add starts its torrent only with the setting on and not asked for paused (#1962).
#[test]
fn an_add_starts_only_with_the_setting_on_and_not_asked_for_paused() {
    for (start_new_torrents, paused, starts) in [(true, false, true), (true, true, false), (false, false, false), (false, true, false)] {
        assert_eq!(Settings { start_new_torrents, ..plain() }.starts(paused), starts, "{start_new_torrents}, paused {paused}");
    }
}

/// Carried out, one [`Do`] after another, the world runs with the settings, each Do once.
#[test]
fn carrying_out_what_next_says_makes_the_world_run_with_the_settings() {
    for state in State::every() {
        for start in Told::every() {
            let mut world = start.settings.clone();
            let mut done = Vec::new();
            while let Some(todo) = next(&state, &world, start.on) {
                assert!(!done.contains(&todo), "{todo:?} twice, from {start:?} to {state:?}");
                world = carried_out(&world, &todo, &state);
                done.push(todo);
            }
            world.listen_port = state.settings.listen_port;
            // Nothing is told of it: each add reads it.
            world.start_new_torrents = state.settings.start_new_torrents;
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
                let change = changes.push(SettingName::ALL[i % SettingName::ALL.len()], Some(i as u64), i as u64);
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
