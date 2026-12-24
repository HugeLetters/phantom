//! The fake's settings are the service's machine's (`settings_changes`): over generated
//! changes and undos, what it answers and keeps is what the machine decides from what it kept
//! before, and the only thing it adds is its mechanics (a start of the pretend engine deciding the
//! port). The service checks itself against the same machine (`service/src/run.rs`), so the two
//! can't disagree.

use std::num::NonZeroU16;

use proptest::prelude::*;
use proto::{AbsolutePath, Direction, Ratio, SeedTime, Setting, SpeedLimit, Unavailable};
use settings_changes::{self as rules, Command, Event, Observed};

use super::MemoryService;
use client::Failure;

const TAKEN: u16 = 40_000;
const GONE: &str = "/Volumes/MyDisk/films";

/// A speed limit, its bounds among them.
fn speed() -> impl Strategy<Value = SpeedLimit> {
    prop_oneof![Just(SpeedLimit::MIN), Just(SpeedLimit::MAX), SpeedLimit::MIN..=SpeedLimit::MAX].prop_map(|b| SpeedLimit::new(b).unwrap())
}

fn setting() -> impl Strategy<Value = Setting> {
    let direction = prop_oneof![Just(Direction::Download), Just(Direction::Upload)];
    let folder = prop_oneof![Just(GONE), Just("/films"), Just("/music")].prop_map(|f| AbsolutePath::new(f).unwrap());
    let port = prop_oneof![Just(TAKEN), Just(51413u16), Just(6881)].prop_map(|p| NonZeroU16::new(p).unwrap());
    prop_oneof![
        proptest::option::of(folder).prop_map(Setting::DefaultDestination),
        proptest::option::of(port).prop_map(Setting::ListenPort),
        proptest::option::of(any::<bool>()).prop_map(Setting::Upnp),
        proptest::option::of(any::<bool>()).prop_map(Setting::KeepAwake),
        (direction, proptest::option::of(speed())).prop_map(|(direction, limit)| Setting::SpeedLimit { direction, limit }),
        proptest::option::of(prop_oneof![Just(1), Just(Ratio::MAX_HUNDREDTHS), 1..1000u64])
            .prop_map(|h| Setting::SeedRatio(h.map(|h| Ratio::new(h).unwrap()))),
        proptest::option::of(prop_oneof![Just(1), Just(SeedTime::MAX_MINUTES), 1..1000u64])
            .prop_map(|m| Setting::SeedTime(m.map(|m| SeedTime::new(m).unwrap()))),
    ]
}

/// The machine's decision for `event` on what the fake kept, then, if the engine started again,
/// the port that start decided, as the fake's pretend OS has it.
fn decided(fake: &MemoryService, event: &Event) -> Result<rules::State, proto::Refusal> {
    let after = rules::decide(&fake.settings, event)?;
    let mut world = fake.running_with.clone();
    let on = fake.starting(world.listen_port).on;
    let mut restarts = false;
    while let Some(todo) = rules::next(&after, &world, on) {
        restarts |= todo == rules::Do::Restart;
        world = rules::carried_out(&world, &todo, &after);
    }
    if !restarts {
        return Ok(after);
    }
    let started = Observed::Started(fake.starting(after.settings.listen_port).port);
    Ok(rules::decide(&after, &Event::Observed(started)).expect("never refused"))
}

proptest! {
    #[test]
    fn the_fakes_settings_are_the_machines(steps in proptest::collection::vec(proptest::option::of(setting()), 1..24)) {
        let mut fake = MemoryService::new()
            .unreachable(GONE, Unavailable::DriveNotConnected { name: "MyDisk".into() })
            .port_taken(TAKEN);
        for step in steps {
            let before = fake.settings.clone();
            let event = match &step {
                Some(setting) => Event::Command(Command::set(setting.clone(), Some(3), |folder| fake.unreachable.get(&**folder).cloned())),
                None => Event::Command(Command::Undo),
            };
            let expected = decided(&fake, &event);
            let answered = match step {
                Some(setting) => fake.change_setting(setting, Some(3)).map(|set| (set.settings, set.change)),
                None => fake.undo_setting_now().map(|undone| (undone.settings, Some(undone.change))),
            };
            match (&answered, &expected) {
                (Err(Failure::Refused(refusal)), Err(decided)) => prop_assert_eq!(refusal, decided),
                (Ok((settings, change)), Ok(decided)) => {
                    prop_assert_eq!(&fake.settings, decided, "kept as decided");
                    let made = match event {
                        Event::Command(Command::Undo) => before.changes.newest().cloned(),
                        _ => decided.made_since(&before),
                    };
                    prop_assert_eq!(change, &made, "the change it answers is the one decided");
                    let stored = &decided.settings;
                    prop_assert_eq!(
                        (&settings.default_destination, settings.upnp, settings.keep_awake, settings.speed_limits, settings.seeding),
                        (&stored.default_destination, stored.upnp, stored.keep_awake, stored.speed_limits, stored.seeding),
                        "answered as kept"
                    );
                    prop_assert_eq!(Some(settings.listen_port), stored.listen_port, "listening as started");
                    prop_assert_eq!(fake.snapshot().settings.unwrap().changes, decided.changes.listed(), "listing what it keeps");
                }
                (answer, decided) => prop_assert!(false, "answered {:?}, decided {:?}", answer, decided),
            }
        }
    }
}
