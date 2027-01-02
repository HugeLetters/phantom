//! The service's settings as Settings shows them (#257): the [`SERVICE`] table (each setting's name,
//! tab, control and palette keywords), the switches, how a field's text reads as a change, and the
//! way a change goes to the service and its answer comes back to the sheet ([`ask`], [`answer`]).
//! The sending itself is the main window's ([`crate::model::send_setting`]): it has the service.

use client::setting::ValueProblem;
use client::{Failure, display, setting};
use proto::{Direction, SeedingLimit, Setting, SettingName, Settings};

use super::Phantom;
use crate::commands::Scope;
use crate::notice::Notice;
use crate::service::Done;

use super::*;

/// A service setting that's on or off, shown as a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Switch {
    StartNewTorrents,
    KeepAwake,
    Upnp,
}

impl Switch {
    /// What `setting`, sent, asks of this switch: on or off, if it's this switch's.
    pub(super) fn asked(self, setting: &Setting) -> Option<bool> {
        match (self, setting) {
            (Switch::StartNewTorrents, Setting::StartNewTorrents(on))
            | (Switch::KeepAwake, Setting::KeepAwake(on))
            | (Switch::Upnp, Setting::Upnp(on)) => *on,
            (
                _,
                Setting::DefaultDestination(_)
                | Setting::ListenPort(_)
                | Setting::Upnp(_)
                | Setting::StartNewTorrents(_)
                | Setting::KeepAwake(_)
                | Setting::SpeedLimit { .. }
                | Setting::SeedRatio(_)
                | Setting::SeedTime(_),
            ) => None,
        }
    }

    /// The switch's key.
    pub fn key(self) -> &'static str {
        match self {
            Switch::StartNewTorrents => "start-new-torrents-switch",
            Switch::KeepAwake => "keep-awake-switch",
            Switch::Upnp => "upnp-switch",
        }
    }

    pub fn stored(self, settings: &Settings) -> bool {
        match self {
            Switch::StartNewTorrents => settings.start_new_torrents,
            Switch::KeepAwake => settings.keep_awake,
            Switch::Upnp => settings.upnp,
        }
    }

    pub fn set(self, on: bool) -> Setting {
        match self {
            Switch::StartNewTorrents => Setting::StartNewTorrents(Some(on)),
            Switch::KeepAwake => Setting::KeepAwake(Some(on)),
            Switch::Upnp => Setting::Upnp(Some(on)),
        }
    }
}

/// How a service setting is changed: its control.
#[derive(Clone, Copy, Debug)]
pub enum Control {
    /// A folder chosen in a picker, or cleared.
    Folder,
    Switch(Switch),
    /// A text field, applied by Return or as it loses the focus.
    Field(Field),
}

/// How wide every text field of General and Network is (#87): one width, so the values line up on both edges.
pub const FIELD: f32 = 120.0;

/// A service setting's text field: how it's drawn, what it shows of the settings, and its text
/// read as the change it asks for. Only the text is read here: what the change then does, and
/// what's refused, the service's `settings_changes` decides (the fake's too).
#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// The field's key: `port-field`.
    pub key: &'static str,
    /// How wide it is.
    pub width: f32,
    /// What it shows while empty: "Unlimited". `None` for one that's never empty.
    pub placeholder: Option<&'static str>,
    /// What it shows of `settings`: the value exactly, or empty for none.
    pub text: fn(&Settings) -> String,
    /// Its text as the change it asks for, or why the text can't be one.
    pub parse: fn(&str) -> Result<Setting, ValueProblem>,
    /// What the value means, under the row.
    pub meaning: fn(&Settings) -> String,
    /// A button beside it that sets it back to what the service picks, while that's not what it is.
    pub reset: Option<Reset>,
}

/// A field's button that sets its setting back: the port's Pick automatically.
#[derive(Clone, Copy, Debug)]
pub struct Reset {
    pub key: &'static str,
    pub label: &'static str,
    /// Whether it shows, for `settings`.
    pub shown: fn(&Settings) -> bool,
    /// The change it asks for.
    pub to: fn() -> Setting,
}

/// A service setting, declared once: what Settings draws its row from, what the palette lists it
/// by, and how its control changes it. One row of [`SERVICE`], so no one keeps a list of their own.
#[derive(Debug)]
pub struct ServiceSetting {
    pub name: SettingName,
    /// Its name in the settings file, which its row is keyed by: `name`'s.
    pub key: &'static str,
    /// The tab its row is on.
    pub tab: Tab,
    pub control: Control,
    /// Other names the palette finds it by, never shown.
    pub keywords: &'static [&'static str],
    /// Where the palette can list it: both windows, with nothing over Settings.
    pub scope: Scope,
}

impl ServiceSetting {
    const fn new(name: SettingName, tab: Tab, control: Control, keywords: &'static [&'static str]) -> Self {
        Self { name, key: name.key(), tab, control, keywords, scope: Scope::CLOSED }
    }

    /// What Settings calls it: "Keep awake".
    pub fn label(&self) -> &'static str {
        display::settings::setting_label(self.key)
    }

    /// Its text field, if it has one.
    pub fn field(&self) -> Option<&Field> {
        match &self.control {
            Control::Field(field) => Some(field),
            Control::Folder | Control::Switch(_) => None,
        }
    }
}

/// Every service setting, in the order the tabs show their rows.
pub const SERVICE: [ServiceSetting; 9] = [
    ServiceSetting::new(
        SettingName::DefaultDestination,
        Tab::General,
        Control::Folder,
        &["downloads", "destination", "save", "location", "directory", "path"],
    ),
    ServiceSetting::new(
        SettingName::StartNewTorrents,
        Tab::General,
        Control::Switch(Switch::StartNewTorrents),
        &["autostart", "automatically", "add", "download"],
    ),
    ServiceSetting::new(
        SettingName::KeepAwake,
        Tab::General,
        Control::Switch(Switch::KeepAwake),
        &["sleep", "caffeinate", "wake", "power", "insomnia"],
    ),
    ServiceSetting::new(
        SettingName::SeedRatio,
        Tab::General,
        Control::Field(Field {
            key: "seed-ratio-field",
            width: FIELD,
            placeholder: Some("Never"),
            text: |settings| seeding_text(settings, SeedingLimit::Ratio),
            parse: |text| seeding_change(SeedingLimit::Ratio, text),
            meaning: |_| display::settings::seed_ratio_rule().to_owned(),
            reset: None,
        }),
        &["share", "upload", "limit"],
    ),
    ServiceSetting::new(
        SettingName::SeedTime,
        Tab::General,
        Control::Field(Field {
            key: "seed-time-field",
            width: FIELD,
            placeholder: Some("Never"),
            text: |settings| seeding_text(settings, SeedingLimit::Time),
            parse: |text| seeding_change(SeedingLimit::Time, text),
            meaning: |_| display::settings::seed_time_rule().to_owned(),
            reset: None,
        }),
        &["share", "upload", "limit", "duration", "hours"],
    ),
    ServiceSetting::new(
        SettingName::ListenPort,
        Tab::Network,
        Control::Field(Field {
            key: "port-field",
            width: FIELD,
            placeholder: None,
            text: port_text,
            parse: |text| setting::port(text).map(|port| Setting::ListenPort(Some(port))),
            meaning: |settings| display::sentence(&display::listen_port(settings.listen_port, settings.listening_on)),
            reset: Some(Reset {
                key: "pick-port",
                label: "Pick automatically",
                shown: |settings| matches!(settings.listen_port, proto::ListenPort::Pinned(_)),
                to: || Setting::ListenPort(None),
            }),
        }),
        &["incoming", "connection", "tcp"],
    ),
    ServiceSetting::new(
        SettingName::Upnp,
        Tab::Network,
        Control::Switch(Switch::Upnp),
        &["forwarding", "nat", "router", "network", "connection"],
    ),
    ServiceSetting::new(
        SettingName::DownloadLimit,
        Tab::Network,
        Control::Field(Field {
            key: "download-limit-field",
            width: FIELD,
            placeholder: Some("Unlimited"),
            text: |settings| limit_text(settings, Direction::Download),
            parse: |text| limit_change(Direction::Download, text),
            meaning: |_| display::settings::speed_limit_rule().to_owned(),
            reset: None,
        }),
        &["speed", "bandwidth", "throttle", "slow", "rate"],
    ),
    ServiceSetting::new(
        SettingName::UploadLimit,
        Tab::Network,
        Control::Field(Field {
            key: "upload-limit-field",
            width: FIELD,
            placeholder: Some("Unlimited"),
            text: |settings| limit_text(settings, Direction::Upload),
            parse: |text| limit_change(Direction::Upload, text),
            meaning: |_| display::settings::speed_limit_rule().to_owned(),
            reset: None,
        }),
        &["speed", "bandwidth", "throttle", "slow", "rate"],
    ),
];

/// A speed limit's text as its change: a speed, or unlimited when it's empty.
fn limit_change(direction: Direction, text: &str) -> Result<Setting, ValueProblem> {
    let limit = if text.trim().is_empty() { None } else { Some(setting::speed(text)?) };
    Ok(Setting::SpeedLimit { direction, limit })
}

/// A seeding limit's text as its change: a ratio or a time, or never when it's empty.
fn seeding_change(at: SeedingLimit, text: &str) -> Result<Setting, ValueProblem> {
    let text = (!text.trim().is_empty()).then_some(text);
    Ok(match at {
        SeedingLimit::Ratio => Setting::SeedRatio(text.map(setting::ratio).transpose()?),
        SeedingLimit::Time => Setting::SeedTime(text.map(setting::seed_time).transpose()?),
    })
}

/// The service setting keyed `key`.
pub fn service_setting(key: &str) -> Option<&'static ServiceSetting> {
    SERVICE.iter().find(|s| s.key == key)
}

/// The service setting `name`.
pub fn service(name: SettingName) -> &'static ServiceSetting {
    SERVICE.iter().find(|s| s.name == name).expect("every service setting is in SERVICE")
}

/// A limit as its field shows it: exactly, or empty when unlimited.
pub fn limit_text(settings: &Settings, direction: Direction) -> String {
    settings.speed_limits.get(direction).map(display::speed_limit).unwrap_or_default()
}

/// A seeding limit as its field shows it: exactly, or empty when never.
pub fn seeding_text(settings: &Settings, at: SeedingLimit) -> String {
    match at {
        SeedingLimit::Ratio => settings.seeding.ratio.map(display::ratio),
        SeedingLimit::Time => settings.seeding.time.map(display::seed_time),
    }
    .unwrap_or_default()
}

/// A seeding limit's name in the settings file: for tests, which find its row by it.
#[cfg(test)]
pub fn seeding_name(at: SeedingLimit) -> &'static str {
    match at {
        SeedingLimit::Ratio => Setting::SeedRatio(None),
        SeedingLimit::Time => Setting::SeedTime(None),
    }
    .name()
    .key()
}

/// A limit's name in the settings file: for tests, which find its row by it.
#[cfg(test)]
pub fn limit_name(direction: Direction) -> &'static str {
    Setting::SpeedLimit { direction, limit: None }.name().key()
}

/// The port a person set or the service picked; while a pinned one is taken, still that one.
pub fn port_text(settings: &Settings) -> String {
    settings.listen_port.port().to_string()
}

/// Return in a field: `setting` sent, unless it's what's stored and no change of its setting is on
/// its way, when the field only shows it again: nothing changes, so there's no step for ⌘Z to take.
pub(super) fn send_field(s: &mut SettingsWindow, setting: Setting) {
    let Some(sheet) = &mut s.sheet else { return };
    let stored = sheet.service.clone().filter(|stored| holds(stored, &setting));
    match stored {
        Some(stored) if !sheet.waiting.iter().any(|w| w.name() == setting.name()) => sheet.answered(Row::Service(setting.name()), stored),
        Some(_) | None => ask(s, setting),
    }
}

/// Whether `settings` already hold what a field's `setting` sets.
pub(crate) fn holds(settings: &Settings, setting: &Setting) -> bool {
    match setting {
        Setting::ListenPort(Some(port)) => settings.listen_port == proto::ListenPort::Pinned(*port),
        Setting::SpeedLimit { direction, limit } => settings.speed_limits.get(*direction) == *limit,
        Setting::SeedRatio(ratio) => settings.seeding.ratio == *ratio,
        Setting::SeedTime(time) => settings.seeding.time == *time,
        Setting::ListenPort(None)
        | Setting::DefaultDestination(_)
        | Setting::Upnp(_)
        | Setting::StartNewTorrents(_)
        | Setting::KeepAwake(_) => false,
    }
}

/// Sends `setting`, its control showing it as asked until it's answered: a change to undo, if it
/// changes anything.
pub(super) fn ask(s: &mut SettingsWindow, setting: Setting) {
    // A field this change took the focus from is applied first: the order a person made them in.
    follow_focus(s);
    if let Some(sheet) = &mut s.sheet {
        sheet.waiting.push(setting.clone());
    }
    s.main.post(move |s, _| crate::model::send_setting(s, setting, |_| {}));
}

/// The setting a row of the sheet changes, by its key in the settings file; none for a row that
/// isn't one setting's (reading them all, a theme's field).
fn row_setting(row: Row) -> Option<&'static str> {
    match row {
        Row::Service(name) => Some(name.key()),
        Row::All | Row::Color(..) | Row::ThemeName | Row::Image => None,
    }
}

/// The answer to a change of `row`, or to opening: shown while the sheet's open. A refusal shows
/// under its row; a failure (the torrents didn't start again with a new port, say) also goes to
/// the status bar as an error, which outlives the sheet.
pub(crate) fn answer(row: Row, again: Option<Setting>) -> Done<Result<Settings, Failure>> {
    Box::new(move |s: &mut Phantom, result, _| {
        if let Err(failure @ (Failure::Failed(_) | Failure::Lost(_) | Failure::Stuck { .. } | Failure::Error(_))) = &result {
            let of = row_setting(row).map(|key| display::settings::setting_short(key).to_owned()).unwrap_or_default();
            let why = display::sentence(&format!("{failure:#}"));
            let open = row_setting(row).map(crate::model::retry::open_settings);
            let again = again.clone().map(crate::model::retry::setting);
            let notice = Notice::error(display::settings::setting_not_changed()).with_listing(display::notice::Listing::new(&of, &why));
            s.bar.tell(notice.with_actions(again.into_iter().chain(open).collect()));
        }
        s.settings.post(move |s, _| {
            let Some(sheet) = &mut s.sheet else { return };
            if let Some(at) = sheet.waiting.iter().position(|w| Row::Service(w.name()) == row) {
                sheet.waiting.remove(at);
            }
            match result {
                Ok(settings) => sheet.answered(row, settings),
                Err(e) => sheet.refuse(row, display::sentence(&format!("{e:#}"))),
            }
        });
    })
}
