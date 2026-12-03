//! The service settings' declarations ([`SERVICE`]): each control asks only for its own setting.
//! Before, a row, the change on its way and the setting sent were three names of their own
//! (`Row::Port`, `Waiting::Port`, a `Setting` beside them), and nothing stopped them naming three
//! settings: now the row and what's waiting are the sent `Setting`'s, so only the declaration can
//! still get it wrong, and this checks it can't.

use std::num::NonZeroU16;

use proptest::prelude::*;
use proto::{ListenPort, Ratio, SeedTime, SeedingLimits, Setting, SettingName, Settings, SpeedLimit, SpeedLimits};

use super::{Control, SERVICE, Switch, service};

/// Settings with these values; the rest as a fresh service has them.
fn settings(port: ListenPort, limits: [Option<u64>; 2], ratio: Option<u64>, minutes: Option<u64>) -> Settings {
    let [download, upload] = limits.map(|l| l.and_then(|b| SpeedLimit::new(b).ok()));
    Settings {
        default_destination: None,
        default_destination_unavailable: None,
        listening_on: port.port(),
        listen_port: port,
        upnp: true,
        cant_forward: None,
        keep_awake: false,
        speed_limits: SpeedLimits { download, upload },
        seeding: SeedingLimits { ratio: ratio.and_then(|r| Ratio::new(r).ok()), time: minutes.and_then(|m| SeedTime::new(m).ok()) },
        reset: Vec::new(),
        records_set_aside: None,
    }
}

fn any_settings() -> impl Strategy<Value = Settings> {
    let port = (1..=u16::MAX, any::<bool>()).prop_map(|(port, pinned)| {
        let port = NonZeroU16::new(port).expect("not 0");
        if pinned { ListenPort::Pinned(port) } else { ListenPort::Picked(port) }
    });
    let limit = proptest::option::of(1u64..=10_000_000_000);
    (port, [limit.clone(), limit], proptest::option::of(0u64..=100_000), proptest::option::of(0u64..=1_000_000))
        .prop_map(|(port, limits, ratio, minutes)| settings(port, limits, ratio, minutes))
}

/// Every setting is declared once, by its name, under its own key.
#[test]
fn every_service_setting_is_declared_once() {
    for name in SettingName::ALL {
        assert_eq!(SERVICE.iter().filter(|s| s.name == name).count(), 1, "{name:?}");
        assert_eq!(service(name).key, name.key());
    }
    assert_eq!(SERVICE.len(), SettingName::ALL.len());
}

/// A switch asks for its own setting, and shows what it asked while that's on its way; a field's
/// button resets its own.
#[test]
fn a_switch_and_a_reset_ask_for_their_own_setting() {
    for setting in &SERVICE {
        match &setting.control {
            Control::Switch(switch) => {
                for on in [false, true] {
                    let asked = switch.set(on);
                    assert_eq!(asked.name(), setting.name);
                    assert_eq!(switch.asked(&asked), Some(on));
                    let other = [Switch::KeepAwake, Switch::Upnp].into_iter().find(|s| s != switch).expect("two switches");
                    assert_eq!(other.asked(&asked), None, "{other:?} doesn't show {:?}'s change", setting.name);
                }
            }
            Control::Field(field) => {
                if let Some(reset) = field.reset {
                    assert_eq!((reset.to)().name(), setting.name);
                }
            }
            // The folder picker and Clear send the default destination.
            Control::Folder => assert_eq!(Setting::DefaultDestination(None).name(), setting.name),
        }
    }
}

proptest! {
    /// Whatever's typed in a field, the change it reads is of the field's own setting.
    #[test]
    fn a_field_reads_only_its_own_setting(text in "[ 0-9.:,a-zA-Z/-]{0,12}") {
        for setting in &SERVICE {
            let Some(field) = setting.field() else { continue };
            if let Ok(asked) = (field.parse)(&text) {
                prop_assert_eq!(asked.name(), setting.name, "{:?} typed in {}", text, field.key);
            }
        }
    }

    /// What a field shows of the settings reads back as its own setting.
    #[test]
    fn what_a_field_shows_reads_back_as_its_setting(settings in any_settings()) {
        for setting in &SERVICE {
            let Some(field) = setting.field() else { continue };
            let shown = (field.text)(&settings);
            let asked = (field.parse)(&shown);
            prop_assert!(asked.as_ref().is_ok_and(|a| a.name() == setting.name), "{} shows {:?}: {:?}", field.key, shown, asked);
        }
    }
}
