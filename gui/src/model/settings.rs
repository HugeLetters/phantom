//! The Settings window (#257) and what its controls do: [`SettingsWindow`], its own state, with the
//! sheet while it's open. It reaches the service and the undo list through the main window, which
//! owns them ([`crate::windows`]). The service's settings (default destination,
//! keeping the Mac awake, listening port, UPnP, speed limits) are asked for when it opens and changed one at a time, each applied at
//! once: the service answers with all of them as they now are, which the sheet then shows. They
//! stream too, so another client's change shows at once ([`SettingsSheet::observe`]). The App
//! icon is the GUI's own, in [`AppIcon`], and so is the look, the Active Look Preset in
//! [`Looks`](crate::theme::preset::Looks), whose theme settings the editor sheet sets ([`set_theme`]).
//! A value that can't be used is refused with why, under its row, and nothing changes. Each change
//! that takes effect is one step of Undo ([`crate::changes`], #221, #255).
//!
//! A text setting (port, speed limits, seeding limits, theme colors; one path, [`Row`]) is applied by Return, or when its field
//! loses focus ([`follow_focus`], and by hand on closing the sheet or the window losing the front,
//! [`left_window`]) (#254): a value
//! that can't be used isn't kept then, the stored one comes back with the reason under the row.
//! Escape in a field being edited ([`escape`]) puts the stored value back and nothing else.

pub mod customize;
pub mod palette;
pub mod presets;
pub mod size;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use client::setting::ValueProblem;
use client::{Failure, display, setting};
use proto::{Direction, SeedingLimit, Setting, SettingName, Settings};
use rune::{FileDialogOptions, TextEdit, Tx};

use super::Phantom;
use crate::changes::{Presets, Target};
use crate::commands::Scope;
use crate::listed::listed_enum;
use crate::notice::{Notice, NoticeAction};
use crate::platform::app_icon::loader::Loader;
use crate::platform::app_icon::{FILE, FOLLOW, Icons, Manifest};
use crate::service::Done;
use crate::theme::icon::{IconSettings, Tint};
use crate::theme::oklab::Okhsl;
use crate::theme::preset::Appearance;
use crate::theme::preset::LookPreset;
use crate::theme::preset::Looks;
use crate::theme::saved::{Name, Saved, SavedPreset};
use crate::theme::setting::{Kind, Rgb, Value};
use crate::ui::Pick;
use crate::windows::{Inbox, Link, Shared, Window};

/// The Settings window's state: the sheet while it's open, the App icon, and the way to the main
/// window, which has the service and the undo list.
pub struct SettingsWindow {
    /// While the window is open.
    pub sheet: Option<SettingsSheet>,
    pub app_icon: AppIcon,
    /// The Active Look Preset, and the look each Appearance shows: the main window's too.
    pub looks: Shared<Looks>,
    /// The saved Look Presets, which only Settings shows.
    pub saved: Saved,
    /// Why the default destination can't be reached, as the main window's latest snapshot says
    /// (#209): the folder's row shows it as it changes.
    pub default_unavailable: Option<proto::Unavailable>,
    pub main: Link<Phantom>,
    pub inbox: Inbox<SettingsWindow>,
    /// The command palette (⌘P, #434), listing what applies in this window.
    pub palette: super::palette::Palette,
    /// This window, to bring to the front or close.
    pub window: Window,
    /// What the main window was last told of this one ([`tell`]).
    told: Told,
    /// The size the window was left at, kept off macOS ([`size`]).
    pub size: size::WindowSize,
    /// How many sheets have opened over the window ([`open_over`]): the number of the one open,
    /// which the main window says with each of its steps it undoes ([`undo_app`]).
    sheets: u64,
}

impl SettingsWindow {
    pub fn new(
        looks: Shared<Looks>,
        saved: Saved,
        app_icon: AppIcon,
        main: Link<Phantom>,
        inbox: Inbox<SettingsWindow>,
        window: Window,
    ) -> Self {
        Self {
            sheet: None,
            app_icon,
            looks,
            saved,
            default_unavailable: None,
            main,
            inbox,
            palette: Default::default(),
            window,
            told: Told::default(),
            size: Default::default(),
            sheets: 0,
        }
    }

    /// The window's size kept by `size`.
    pub fn with_size(self, size: size::WindowSize) -> Self {
        Self { size, ..self }
    }

    /// Settings alone, linked to no main window, as in a scene of it or a test of one window.
    pub fn detached() -> Self {
        let inbox = crate::windows::link(|| {}).1;
        Self::new(Shared::default(), Saved::default(), AppIcon::default(), crate::windows::detached(), inbox, Window::none())
    }

    /// The looks, to read.
    pub fn looks(&self) -> std::cell::Ref<'_, Looks> {
        self.looks.borrow()
    }
}

/// The sheet: what the Settings window shows while it's open.
pub struct SettingsSheet {
    pub tab: Tab,
    /// As the service last answered; `None` until it has.
    pub service: Option<Settings>,
    /// The port, or what's typed over it until it's sent.
    pub port: TextEdit,
    /// Each limit as [`display::speed_limit`] shows it, empty when unlimited, or what's typed over
    /// it until it's sent.
    pub download_limit: TextEdit,
    pub upload_limit: TextEdit,
    /// Each seeding limit as [`display::ratio`] or [`display::seed_time`] shows it, empty when
    /// never, or what's typed over it until it's sent.
    pub seed_ratio: TextEdit,
    pub seed_time: TextEdit,
    /// Why each row's last change was refused, until its next change.
    pub refused: Vec<Refused>,
    /// The sheet over the window, while one is open: one at a time ([`open_over`]).
    pub over: Option<Over>,
    /// The chip an undo of an Apply focuses, with `focus` naming the saved presets.
    pub chip: Option<Chip>,
    /// Changes sent and not answered yet, oldest first: a control shows what was last asked of it.
    pub waiting: Vec<Setting>,
    /// The setting, by its name in the settings file, whose control takes focus as the sheet opens.
    pub focus: Option<&'static str>,
    /// The text fields that had the focus when the last frame began, to see one let go of it.
    pub had_focus: Vec<Row>,
    /// Save as…, while it's open.
    pub save_as: Option<SaveAs>,
    /// Where an edit goes that's for a color field no longer shown (an Apply or an undo changed
    /// the theme under it, and the window still had it focused): nowhere.
    gone: TextEdit,
}

/// The sheet over Settings: at most one is open, and opening one ends the one open first
/// ([`open_over`]). Each is an undo session of its own ([`crate::changes::session`]). Save as… is
/// no sheet: it's a line on the Appearance tab, which one can cover.
pub enum Over {
    /// A Look Preset being edited.
    Look(EditSheet),
    /// The App icon's: a tile for every icon, each with its chips.
    Icons(IconSheet),
    /// The App icon's Customize.
    Customize(customize::Customize),
}

impl Over {
    /// Its undo session.
    fn session(&self) -> crate::changes::session::Sheet {
        use crate::changes::session::Sheet;
        match self {
            Over::Look(_) => Sheet::Editor,
            Over::Icons(_) => Sheet::Icons,
            Over::Customize(_) => Sheet::Customize,
        }
    }
}

/// The App icon's sheet: what the icon was when it opened, for the one undo step its Done keeps.
pub struct IconSheet {
    pub opened: Option<Icons>,
}

/// One editor's own state, over the Look Preset it edits.
#[derive(Default)]
pub struct Editor {
    /// The rows shown split, a control in each half's column, though both hold the same value
    /// ([`THEME`] for the Theme row): split by hand, or set in one column since it opened. A row
    /// whose values differ (themes, for the Theme row) shows split anyway.
    pub split: BTreeSet<&'static str>,
    /// The pop-up open: its row's key ([`THEME`] for the Theme row, else a setting's) and side.
    pub menu: Option<(&'static str, Side)>,
    /// Each color setting's field, by which side it sets and its key, or what's typed over it
    /// until it's applied (Return, or the field losing focus).
    pub colors: Vec<ColorField>,
    /// The sections that fold ("Every color") opened, by key.
    pub open: BTreeSet<&'static str>,
    /// An undo closed the picker: the control it shows takes the focus by its key, or Rune would
    /// hand it back to the picker's swatch.
    pub refocus: bool,
    /// A color's picker, open beside its swatch.
    pub picker: Option<Picker>,
}

/// A color's picker, open beside the swatch of the setting `key` on `side`, its hex field that
/// setting's [`ColorField`].
pub struct Picker {
    pub side: Side,
    pub key: &'static str,
    /// Where its markers are: kept, so a hue stays where it was while the color is gray.
    pub at: Okhsl,
    /// The Look Presets as a drag began: the drag is one step of Undo, from these.
    drag: Option<Presets>,
}

/// The sheet over Settings that edits a Look Preset, the Active look or a saved one: its editor.
/// On a saved preset both windows show it while it's open (a preview, never kept); on the Active
/// look, it's the look itself. Cancel puts back what it opened on; Done keeps its changes, as one
/// step of Undo.
pub struct EditSheet {
    pub target: Target,
    pub editor: Editor,
    /// The Look Presets as they were when it opened.
    pub opened: Presets,
    /// The theme setting whose control takes the focus, as an undo shows it, and the side it set
    /// ([`focused_side`]).
    pub focus: Option<(&'static str, Side)>,
}

/// A chip of a saved Look Preset's row: ◐ (`half` is `None`), ☀ or ☾.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: Name,
    pub half: Option<Appearance>,
}

/// Save as…: the name typed, and, for a name a saved preset has, the question whether to replace
/// it.
pub struct SaveAs {
    pub name: TextEdit,
    pub replace: Option<Name>,
}

/// A service setting that's on or off, shown as a switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Switch {
    KeepAwake,
    Upnp,
}

impl Switch {
    /// What `setting`, sent, asks of this switch: on or off, if it's this switch's.
    fn asked(self, setting: &Setting) -> Option<bool> {
        match (self, setting) {
            (Switch::KeepAwake, Setting::KeepAwake(on)) | (Switch::Upnp, Setting::Upnp(on)) => *on,
            (
                _,
                Setting::DefaultDestination(_)
                | Setting::ListenPort(_)
                | Setting::Upnp(_)
                | Setting::KeepAwake(_)
                | Setting::SpeedLimit { .. }
                | Setting::StopSeeding { .. },
            ) => None,
        }
    }

    /// The switch's key.
    pub fn key(self) -> &'static str {
        match self {
            Switch::KeepAwake => "keep-awake-switch",
            Switch::Upnp => "upnp-switch",
        }
    }

    pub fn stored(self, settings: &Settings) -> bool {
        match self {
            Switch::KeepAwake => settings.keep_awake,
            Switch::Upnp => settings.upnp,
        }
    }

    pub fn set(self, on: bool) -> Setting {
        match self {
            Switch::KeepAwake => Setting::KeepAwake(Some(on)),
            Switch::Upnp => Setting::Upnp(Some(on)),
        }
    }
}

listed_enum! {
    /// The sheet's tabs, in order; each setting is on one of them.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Tab {
        /// The default destination, keeping the Mac awake, and when seeding stops.
        #[default]
        General,
        /// The listening port, UPnP and the speed limits.
        Network,
        /// The Look Presets (the Active look and the saved ones, whose editor sheet sets a theme in each
        /// Appearance and its settings), then the App icon section.
        Appearance,
    }
}

impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Tab::General => display::settings::settings_tabs()[0],
            Tab::Network => display::settings::settings_tabs()[1],
            Tab::Appearance => display::settings::settings_tabs()[2],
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
pub const SERVICE: [ServiceSetting; 8] = [
    ServiceSetting::new(
        SettingName::DefaultDestination,
        Tab::General,
        Control::Folder,
        &["downloads", "destination", "save", "location", "directory", "path"],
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
            width: 84.0,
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
            width: 100.0,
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
            width: 84.0,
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
            width: 120.0,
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
            width: 120.0,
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
    Ok(Setting::SpeedLimit { direction, bytes_per_sec: limit.map(u64::from) })
}

/// A seeding limit's text as its change: a ratio or a time, or never when it's empty.
fn seeding_change(at: SeedingLimit, text: &str) -> Result<Setting, ValueProblem> {
    let value = match (text.trim().is_empty(), at) {
        (true, _) => None,
        (false, SeedingLimit::Ratio) => Some(setting::ratio(text)?.hundredths()),
        (false, SeedingLimit::Time) => Some(setting::seed_time(text)?.minutes()),
    };
    Ok(Setting::StopSeeding { at, value })
}

/// The service setting keyed `key`.
pub fn service_setting(key: &str) -> Option<&'static ServiceSetting> {
    SERVICE.iter().find(|s| s.key == key)
}

/// The service setting `name`.
pub fn service(name: SettingName) -> &'static ServiceSetting {
    SERVICE.iter().find(|s| s.name == name).expect("every service setting is in SERVICE")
}

/// The settings of the Appearance tab, by their names in `gui.json`, after the service's.
const APPEARANCE: [&str; 3] = ["look_preset", "saved_presets", "app_icon"];

/// Every setting the sheet shows, by its name in its settings file: the service's, then
/// Appearance's.
pub const SETTINGS: [&str; SERVICE.len() + APPEARANCE.len()] = {
    let mut out = [""; SERVICE.len() + APPEARANCE.len()];
    let mut i = 0;
    while i < SERVICE.len() {
        out[i] = SERVICE[i].key;
        i += 1;
    }
    while i < out.len() {
        out[i] = APPEARANCE[i - SERVICE.len()];
        i += 1;
    }
    out
};

/// The tab a setting is on; a name of something in one (`look_preset.light.tone`), its tab.
pub fn tab_of(setting: &str) -> Option<Tab> {
    let setting = setting_of(setting);
    match service_setting(setting) {
        Some(service) => Some(service.tab),
        None => (APPEARANCE.contains(&setting) || setting == "app_icon_settings").then_some(Tab::Appearance),
    }
}

/// The setting a reset name is in: `look_preset` for `look_preset.light.tone`.
pub fn setting_of(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// Which Theme Looks a theme setting's control sets: both, while they're the same theme and the
/// field isn't split, or one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Side {
    Both,
    Only(Appearance),
}

impl Side {
    pub fn appearances(self) -> &'static [Appearance] {
        match self {
            Side::Both => &Appearance::BOTH,
            Side::Only(Appearance::Light) => &[Appearance::Light],
            Side::Only(Appearance::Dark) => &[Appearance::Dark],
        }
    }

    /// Its part of a control's key: `both`, `light`, `dark`.
    pub fn key(self) -> &'static str {
        match self {
            Side::Both => "both",
            Side::Only(appearance) => appearance.key(),
        }
    }
}

/// A color setting's text field.
pub struct ColorField {
    pub side: Side,
    pub key: &'static str,
    pub text: TextEdit,
}

/// What a refusal is about: the row it shows under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    /// Reading the settings: under the sheet's title.
    All,
    /// A service setting's row.
    Service(SettingName),
    /// A color theme setting's field, in the sheet's editor, on a side.
    Color(Side, &'static str),
    /// The name to save the active Look Preset as.
    PresetName,
    /// The App icon's sheet: an image added that can't be read.
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub row: Row,
    /// The row's field's text it's about, for a row with a field; it goes once the text changes.
    pub text: String,
    pub message: String,
}

impl SettingsSheet {
    /// Open on `tab`, showing `settings` as already answered: for scenes.
    pub fn showing(tab: Tab, settings: Settings) -> Self {
        let mut sheet = Self { tab, ..Self::new() };
        sheet.answered(Row::All, settings);
        sheet
    }

    fn new() -> Self {
        Self {
            tab: Tab::default(),
            service: None,
            port: TextEdit::new(""),
            download_limit: TextEdit::new(""),
            upload_limit: TextEdit::new(""),
            seed_ratio: TextEdit::new(""),
            seed_time: TextEdit::new(""),
            refused: Vec::new(),
            over: None,
            chip: None,
            waiting: Vec::new(),
            focus: None,
            had_focus: Vec::new(),
            save_as: None,
            gone: TextEdit::new(""),
        }
    }

    /// Why `row`'s value was refused, while it's still about what the row shows: for a row with a
    /// field, until its text changes.
    pub fn refused(&self, row: Row) -> Option<&str> {
        let refused = self.refused.iter().find(|r| r.row == row)?;
        self.field(row).is_none_or(|field| refused.text == field.text).then_some(&refused.message)
    }

    /// The text field of a row that has one.
    fn field(&self, row: Row) -> Option<&TextEdit> {
        match row {
            Row::Service(name) => self.text(name),
            Row::Color(side, key) => self.editor()?.color(side, key).map(|f| &f.text),
            Row::PresetName => self.save_as.as_ref().map(|a| &a.name),
            Row::All | Row::Image => None,
        }
    }

    fn field_mut(&mut self, row: Row) -> Option<&mut TextEdit> {
        match row {
            Row::Service(name) => self.text_mut(name),
            Row::Color(side, key) => self.editor_mut()?.color_mut(side, key).map(|f| &mut f.text),
            Row::PresetName => self.save_as.as_mut().map(|a| &mut a.name),
            Row::All | Row::Image => None,
        }
    }

    /// The text field of the service setting `name`, if it has one ([`Control::Field`]).
    pub fn text(&self, name: SettingName) -> Option<&TextEdit> {
        match name {
            SettingName::ListenPort => Some(&self.port),
            SettingName::DownloadLimit => Some(self.limit(Direction::Download)),
            SettingName::UploadLimit => Some(self.limit(Direction::Upload)),
            SettingName::SeedRatio => Some(self.seeding(SeedingLimit::Ratio)),
            SettingName::SeedTime => Some(self.seeding(SeedingLimit::Time)),
            SettingName::DefaultDestination | SettingName::Upnp | SettingName::KeepAwake => None,
        }
    }

    pub fn text_mut(&mut self, name: SettingName) -> Option<&mut TextEdit> {
        match name {
            SettingName::ListenPort => Some(&mut self.port),
            SettingName::DownloadLimit => Some(self.limit_mut(Direction::Download)),
            SettingName::UploadLimit => Some(self.limit_mut(Direction::Upload)),
            SettingName::SeedRatio => Some(self.seeding_mut(SeedingLimit::Ratio)),
            SettingName::SeedTime => Some(self.seeding_mut(SeedingLimit::Time)),
            SettingName::DefaultDestination | SettingName::Upnp | SettingName::KeepAwake => None,
        }
    }

    /// The rows with a text field, in the order the tabs show them, then each color's.
    fn text_rows(&self) -> Vec<Row> {
        let colors = self.editor().into_iter().flat_map(|e| e.colors.iter().map(|f| Row::Color(f.side, f.key)));
        text_rows().chain(colors).collect()
    }

    /// The text of the color field of `key` on `side`, for its edits; one no longer shown edits
    /// nothing.
    pub fn color_edit(&mut self, side: Side, key: &str) -> &mut TextEdit {
        let Some(i) = self.editor().and_then(|e| e.colors.iter().position(|f| f.side == side && f.key == key)) else {
            self.gone = TextEdit::new("");
            return &mut self.gone;
        };
        &mut self.editor_mut().expect("it's shown").colors[i].text
    }

    /// Whether a sheet is open over the window: a Look Preset's, the App icon's, or its Customize.
    pub fn over(&self) -> bool {
        self.over.is_some()
    }

    /// The Look Preset's sheet, while it's the one open.
    pub fn edit(&self) -> Option<&EditSheet> {
        match &self.over {
            Some(Over::Look(edit)) => Some(edit),
            Some(Over::Icons(_) | Over::Customize(_)) | None => None,
        }
    }

    pub fn edit_mut(&mut self) -> Option<&mut EditSheet> {
        match &mut self.over {
            Some(Over::Look(edit)) => Some(edit),
            Some(Over::Icons(_) | Over::Customize(_)) | None => None,
        }
    }

    /// The App icon's sheet, while it's the one open.
    pub fn icons(&self) -> Option<&IconSheet> {
        match &self.over {
            Some(Over::Icons(icons)) => Some(icons),
            Some(Over::Look(_) | Over::Customize(_)) | None => None,
        }
    }

    /// The App icon's Customize sheet, while it's the one open.
    pub fn customize(&self) -> Option<&customize::Customize> {
        match &self.over {
            Some(Over::Customize(customize)) => Some(customize),
            Some(Over::Look(_) | Over::Icons(_)) | None => None,
        }
    }

    pub fn customize_mut(&mut self) -> Option<&mut customize::Customize> {
        match &mut self.over {
            Some(Over::Customize(customize)) => Some(customize),
            Some(Over::Look(_) | Over::Icons(_)) | None => None,
        }
    }

    /// The sheet over the window taken off, if `is` says it's the one open.
    fn take_over(&mut self, is: fn(&Over) -> bool) -> Option<Over> {
        self.over.take_if(|over| is(over))
    }

    /// The sheet's editor, while it's open.
    pub fn editor(&self) -> Option<&Editor> {
        self.edit().map(|e| &e.editor)
    }

    pub fn editor_mut(&mut self) -> Option<&mut Editor> {
        self.edit_mut().map(|e| &mut e.editor)
    }

    /// What the sheet edits, while it's open.
    pub fn target(&self) -> Option<&Target> {
        self.edit().map(|e| &e.target)
    }

    /// What a row's field shows for what's stored; `None` for a row without a field, or before
    /// the service has answered.
    fn stored_text(&self, row: Row, looks: &Looks, saved: &Saved) -> Option<String> {
        if let Row::Color(side, key) = row {
            let presets = Presets::of(looks, saved);
            return shown_color(presets.get(self.target()?)?, side, key).map(Rgb::hex);
        }
        let settings = self.service.as_ref()?;
        match row {
            Row::Service(name) => service(name).field().map(|field| (field.text)(settings)),
            Row::All | Row::Color(..) | Row::PresetName | Row::Image => None,
        }
    }

    /// The text field being edited: focused, with text other than what it shows of what's stored;
    /// the preset's name, with any.
    fn edited(&self, looks: &Looks, saved: &Saved) -> Option<Row> {
        let name = self.save_as.as_ref().filter(|a| a.name.focused && !a.name.text.is_empty()).map(|_| Row::PresetName);
        let stored = self.text_rows().into_iter().find(|&row| {
            let field = self.field(row).expect("a text row has a field");
            field.focused && self.stored_text(row, looks, saved).is_some_and(|stored| field.text != stored)
        });
        stored.or(name)
    }

    pub fn seeding(&self, at: SeedingLimit) -> &TextEdit {
        match at {
            SeedingLimit::Ratio => &self.seed_ratio,
            SeedingLimit::Time => &self.seed_time,
        }
    }

    pub fn seeding_mut(&mut self, at: SeedingLimit) -> &mut TextEdit {
        match at {
            SeedingLimit::Ratio => &mut self.seed_ratio,
            SeedingLimit::Time => &mut self.seed_time,
        }
    }

    pub fn limit(&self, direction: Direction) -> &TextEdit {
        match direction {
            Direction::Download => &self.download_limit,
            Direction::Upload => &self.upload_limit,
        }
    }

    pub fn limit_mut(&mut self, direction: Direction) -> &mut TextEdit {
        match direction {
            Direction::Download => &mut self.download_limit,
            Direction::Upload => &mut self.upload_limit,
        }
    }

    /// A row's field keeps its text, selected to be typed over.
    fn refuse(&mut self, row: Row, message: impl Into<String>) {
        let text = self.field(row).map(|field| field.text.clone()).unwrap_or_default();
        let len = text.len();
        if let Some(field) = self.field_mut(row) {
            field.set_selection(0, len);
        }
        self.refused.retain(|r| r.row != row);
        self.refused.push(Refused { row, text, message: message.into() });
    }

    /// The setting as its switch shows it: as last asked while a change is on its way, else as
    /// stored.
    pub fn switch(&self, switch: Switch) -> Option<bool> {
        let asked = self.waiting.iter().rev().find_map(|setting| switch.asked(setting));
        asked.or(self.service.as_ref().map(|settings| switch.stored(settings)))
    }

    /// The service's answer to a change of `row`: the settings now. A field shows the value once
    /// it's its setting that changed, so what's typed there stays through other changes.
    fn answered(&mut self, row: Row, settings: Settings) {
        for setting in &SERVICE {
            let Some(shows) = setting.field() else { continue };
            if row == Row::All || row == Row::Service(setting.name) {
                let mut field = TextEdit::new((shows.text)(&settings));
                // A field asks for focus through its text, which is selected to be typed over.
                field.focused = row == Row::All && self.focus == Some(setting.key);
                select_all(&mut field);
                *self.text_mut(setting.name).expect("a field's setting has its text") = field;
            }
        }
        self.refused.retain(|r| r.row != row);
        self.service = Some(settings);
    }

    /// The settings as the service streams them (#221): a field still showing what was stored
    /// shows the new value; what's typed over one stays.
    pub fn observe(&mut self, settings: Settings) {
        let Some(old) = self.service.clone() else { return self.answered(Row::All, settings) };
        let follow = |field: &mut TextEdit, was: String, now: String| {
            if field.text == was && now != was {
                let focused = field.focused;
                *field = TextEdit::new(now);
                field.focused = focused;
            }
        };
        for setting in &SERVICE {
            let Some(shows) = setting.field() else { continue };
            let field = self.text_mut(setting.name).expect("a field's setting has its text");
            follow(field, (shows.text)(&old), (shows.text)(&settings));
        }
        self.service = Some(settings);
    }

    /// Whether a field is being edited: focused, with text other than what it shows of what's
    /// stored. ⌘Z is then its own.
    pub fn editing(&self, looks: &Looks, saved: &Saved) -> bool {
        self.edited(looks, saved).is_some()
    }

    /// The service's answer to an undo of `name`: its row shows the value it went back to, whatever
    /// was typed in its field.
    pub fn answered_undo(&mut self, name: SettingName, settings: Settings) {
        self.answered(Row::Service(name), settings);
    }
}

/// `field`'s text selected, to be typed over, while it has the focus.
fn select_all(field: &mut TextEdit) {
    if field.focused {
        let len = field.text.len();
        field.set_selection(0, len);
    }
}

/// The service settings' rows with a text field that applies when it loses focus, in the order the
/// tabs show them.
fn text_rows() -> impl Iterator<Item = Row> {
    SERVICE.iter().filter(|setting| setting.field().is_some()).map(|setting| Row::Service(setting.name))
}

/// After an undo, the setting `key` in Settings (#255): an open sheet shows it at once
/// ([`focus_setting`]); a closed one opens at its tab, its control focused once the settings are
/// read, as Open settings does.
pub fn show_setting(s: &mut SettingsWindow, key: &'static str, tx: Option<&mut Tx>) {
    show(s, key, None, tx);
}

/// Show in Settings (#434): [`show_setting`], and the setting's control takes the focus itself,
/// not as the first of the Tab order: a field through its text, selected; any other by its key,
/// once it's shown.
pub fn show_service(s: &mut SettingsWindow, key: &'static str, tx: &mut Tx) {
    show(s, key, None, Some(&mut *tx));
    let control = match service_setting(key).map(|setting| setting.control) {
        Some(Control::Switch(switch)) => Some(switch.key()),
        Some(Control::Folder) => Some("choose-folder"),
        Some(Control::Field(_)) | None => None,
    };
    if let Some(control) = control {
        tx.focus_when_shown(control, true);
    }
}

/// The saved Look Presets' section, on Appearance.
pub fn show_presets(s: &mut SettingsWindow, tx: &mut Tx) {
    show(s, presets::SETTING, None, Some(tx));
}

/// The App icon's Edit…: Settings at Appearance with the sheet of every icon open, its first chip
/// (◐ of Follow theme) focused.
pub fn show_icons(s: &mut SettingsWindow, tx: &mut Tx) {
    if s.sheet.is_none() {
        open(s);
    }
    s.window.raise();
    close_over(s);
    show_tab(s, Tab::Appearance);
    // The sheet takes the focus: no field under it keeps it, Save as…'s name included.
    if let Some(sheet) = &mut s.sheet {
        unfocus_fields(sheet);
    }
    edit_icons(s);
    tx.blur();
    tx.focus_when_shown("icon-follow-both", true);
}

/// [`show_setting`], with `chip` the one of the saved Look Presets that takes the focus, if the
/// setting is them.
fn show(s: &mut SettingsWindow, key: &'static str, chip: Option<Chip>, tx: Option<&mut Tx>) {
    // It's not in a sheet over the window: that closes, so it shows.
    let sheet_open = s.sheet.as_ref().is_some_and(SettingsSheet::over);
    close_over(s);
    if s.sheet.is_some() {
        s.window.raise();
        focus_setting(s, key, chip.clone(), tx);
        // As the sheet goes, Rune gives the focus back to what opened it: the control asked for
        // takes it once the sheet's gone.
        if sheet_open {
            s.inbox.push(move |s, tx| focus_setting(s, key, chip, Some(tx)));
        }
        return;
    }
    open(s);
    if let Some(sheet) = &mut s.sheet {
        sheet.tab = tab_of(key).unwrap_or(Tab::Appearance);
        sheet.focus = Some(key);
        sheet.chip = chip;
    }
}

/// After an undo, the setting `key` (a settings file's name) on its tab, its control focused: a
/// field through its text, any other as the sheet's first in the Tab order, which the sheet
/// focuses once nothing has the focus; `chip`, the saved Look Presets' one that takes it. With the
/// sheet closed, nothing.
fn focus_setting(s: &mut SettingsWindow, key: &'static str, chip: Option<Chip>, tx: Option<&mut Tx>) {
    let Some(sheet) = &mut s.sheet else { return };
    sheet.tab = tab_of(key).unwrap_or(Tab::Appearance);
    unfocus_fields(sheet);
    sheet.chip = chip;
    let field = service_setting(key).and_then(|setting| sheet.text_mut(setting.name));
    match field {
        Some(field) => {
            field.focused = true;
            select_all(field);
            sheet.focus = None;
        }
        None => {
            sheet.focus = Some(key);
            if let Some(tx) = tx {
                tx.blur();
            }
        }
    }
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
    Setting::StopSeeding { at, value: None }.name().key()
}

/// A limit's name in the settings file: for tests, which find its row by it.
#[cfg(test)]
pub fn limit_name(direction: Direction) -> &'static str {
    Setting::SpeedLimit { direction, bytes_per_sec: None }.name().key()
}

/// The port a person set or the service picked; while a pinned one is taken, still that one.
pub fn port_text(settings: &Settings) -> String {
    settings.listen_port.port().to_string()
}

/// The App icon: what's chosen, what following the theme shows, and what can be chosen. Choosing
/// applies it at once and keeps it in `gui.json`, and a theme's icon that changes shows at once,
/// both through `show`.
pub struct AppIcon {
    /// What the picker offers; `None` when the icons can't be read, and there's nothing to pick.
    pub manifest: Option<Manifest>,
    /// `None` follows the theme.
    pub choice: Option<Icons>,
    /// What following the theme shows: the App icon of the look each Appearance shows.
    pub theme: Icons,
    /// Each icon drawn, by id, once decoded; the picker names those not (yet) drawn.
    pub images: Vec<(String, rune::Image)>,
    /// The image files added as icons of their own, by id ([`crate::platform::app_icon::FILE`]),
    /// in the order they were added; kept in `gui.json`.
    pub added: Vec<String>,
    /// What decodes them, an image added too; `None` where nothing is drawn (tests).
    cache: Option<Rc<rune::ImageCache>>,
    /// Reads the image files, off the main thread in the app ([`Self::load_in_background`]).
    loader: Loader,
    /// The image files kept (in the choice, or among those added) that aren't read yet: a half
    /// naming one shows the theme's icon, and its tile is a placeholder, until it is.
    loading: Vec<String>,
    /// The image files just added, being read and checked: a tile once they are, refused else.
    adding: Vec<String>,
    /// The kept images that couldn't be read: their halves follow the theme, as no step of the user's.
    gone: Vec<String>,
    /// Each icon's own settings ([`crate::theme::icon`]), as `gui.json` keeps them.
    pub tints: IconSettings,
    /// How many sheets are open over the tints: while any is, a change is shown but not kept.
    tints_held: usize,
    /// The tints as they were last kept, which [`Self::release_tints`] compares with.
    tints_kept: IconSettings,
    /// The icons drawn from their settings, for the look each half shows ([`Self::redraw`]).
    drawn: Vec<Drawn>,
    /// The SVGs of the icons drawn from the tints last kept, by id and half: what the Dock shows
    /// ([`Self::shown`]), while a sheet shows picks not kept yet.
    drawn_kept: Vec<(&'static str, Appearance, String)>,
    /// Renders started, and whether [`Self::poll_drawn`] is held: for a test of what shows meanwhile.
    #[cfg(test)]
    pub(crate) started: std::cell::Cell<usize>,
    #[cfg(test)]
    pub(crate) hold_renders: bool,
    show: Box<dyn FnMut(IconChange<'_>)>,
}

/// An icon drawn from its settings in one half: the SVG it's drawn from now, and the image shown.
/// The image is the last render that finished, never one still being made: a new SVG keeps showing
/// the old image until its render is done, then swaps (no white tile in between). Renders don't
/// pile up while a color is dragged: at most one runs (resvg, in Rune's worker, which can't be
/// called off once begun), and `svg` waits for it, each newer one replacing the one waiting, so
/// the ones between are never rendered at all ([`Drawn::drive`], [`Drawn::promote`]). Rune
/// skips a render whose `Image` is dropped only while it waits in its queue (rune#2785): its
/// workers take several at once and run each to the end, so dropping stale renders isn't enough.
struct Drawn {
    id: &'static str,
    half: Appearance,
    /// What the icon is drawn from now.
    svg: String,
    /// The last finished render: what shows.
    image: Option<rune::Image>,
    /// The render running, of an SVG that may already be one behind `svg`.
    rendering: Option<rune::Image>,
    /// `svg` hasn't been started yet: it waits for `rendering`, or for a cache.
    queued: bool,
}

impl Drawn {
    fn new(id: &'static str, half: Appearance, svg: String) -> Self {
        Self { id, half, svg, image: None, rendering: None, queued: true }
    }

    /// Starts rendering `svg` if it hasn't been and nothing else is rendering.
    fn drive(&mut self, cache: Option<&rune::ImageCache>, #[cfg(test)] started: &std::cell::Cell<usize>) {
        if let (true, None, Some(cache)) = (self.queued, &self.rendering, cache) {
            self.rendering = Some(cache.svg(self.svg.as_bytes().to_vec(), DRAWN_PT, 2.0));
            self.queued = false;
            #[cfg(test)]
            started.set(started.get() + 1);
        }
    }

    /// Shows the render that's finished, if one has (one that failed leaves the old image).
    /// Whether the image shown changed.
    fn promote(&mut self) -> bool {
        let Some(done) = self.rendering.take_if(|r| r.is_ready()) else { return false };
        if done.error().is_some() {
            return false;
        }
        self.image = Some(done);
        true
    }
}

/// How big a drawn icon is rendered: 128 pt at 2× (256 px), twice what the biggest tile of one
/// shows (the Customize sheet's, 64 pt), whatever it costs: the full 1024 px took 90 ms, this 5 ms.
/// The Dock and the bundle don't show it (they take the SVG, `AppIcon::shown`).
const DRAWN_PT: f32 = 128.0;

/// What reading an image file came to ([`AppIcon::poll`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Arrival {
    /// An image kept is read: its tile and the halves naming it show it.
    Loaded,
    /// An image kept can't be read: its tile is gone, and its half follows the theme.
    Gone,
    /// An image just added is a tile now.
    Added,
    /// An image just added can't be an icon: why.
    Refused(String),
}

/// What changed about the App icon, for the Dock and the bundle.
pub enum IconChange<'a> {
    /// A new choice, to keep; `None` follows the theme. `Theme` and `Loaded` are only the
    /// Dock's and the bundle's, macOS's (the tests watch them).
    Chose(Option<&'a Icons>),
    /// What following the theme shows.
    #[cfg(any(target_os = "macos", test))]
    Theme(&'a Icons),
    /// The images added as icons, to keep.
    Added(&'a [String]),
    /// An added image has been read: the Dock and the bundle show it if they were waiting for it.
    #[cfg(any(target_os = "macos", test))]
    Loaded(&'a crate::platform::app_icon::Icon),
    /// The icons' own settings, to keep.
    Tints(&'a IconSettings),
}

impl AppIcon {
    /// `manifest`, with `choice` as kept and `theme` what following the theme shows, and `show` to
    /// show (and keep) each change. An image file the choice names is read by [`Self::load`].
    pub fn new(manifest: Option<Manifest>, choice: Option<Icons>, theme: Icons, show: impl FnMut(IconChange<'_>) + 'static) -> Self {
        let mut icon = Self {
            manifest,
            choice,
            theme,
            images: Vec::new(),
            added: Vec::new(),
            cache: None,
            loader: Loader::now(),
            loading: Vec::new(),
            adding: Vec::new(),
            gone: Vec::new(),
            tints: IconSettings::new(),
            tints_held: 0,
            tints_kept: IconSettings::new(),
            drawn: Vec::new(),
            drawn_kept: Vec::new(),
            #[cfg(test)]
            started: std::cell::Cell::new(0),
            #[cfg(test)]
            hold_renders: false,
            show: Box::new(show),
        };
        // A half whose icon isn't there (a shipped one that's gone) follows the theme; an image
        // file's is known once it's read.
        if let (Some(choice), Some(manifest)) = (icon.choice.clone(), &icon.manifest) {
            let known = halves(Some(&choice)).map(|half| half.filter(|id| id.starts_with(FILE) || manifest.icon(id).is_some()));
            icon.choice = choice_of(known);
            for id in halves(icon.choice.as_ref()).into_iter().flatten().filter(|id| id.starts_with(FILE)) {
                // Both halves naming an image read it once.
                if !icon.loading.contains(&id) {
                    icon.loading.push(id);
                }
            }
        }
        icon
    }

    /// With the images added as icons `added`, as `gui.json` keeps them: tiles, placeholders until
    /// [`Self::load`] has read them.
    pub fn with_added(mut self, added: Vec<String>) -> Self {
        // Only image files: a shipped icon's id here is no image added.
        for id in added.into_iter().filter(|id| id.strip_prefix(FILE).is_some_and(|path| !path.is_empty())) {
            if !self.added.contains(&id) {
                self.added.push(id.clone());
            }
            if !self.loading.contains(&id) {
                self.loading.push(id);
            }
        }
        self
    }

    /// With the icons' own settings `tints`, as `gui.json` keeps them; drawn by [`Self::redraw`].
    pub fn with_tints(mut self, tints: IconSettings) -> Self {
        self.tints = crate::theme::icon::stored(&tints);
        self.tints_kept = self.tints.clone();
        self
    }

    /// What the setting `key` of the icon `id` holds in `half`.
    pub fn tint(&self, id: &str, half: Appearance, key: &str) -> Tint {
        crate::theme::icon::tint(&self.tints, id, half, key)
    }

    /// The setting `key` of the icon `id` holds `tint` in `half` from now on, kept; drawn once
    /// [`Self::redraw`] is told the looks.
    pub fn set_tint(&mut self, id: &str, half: Appearance, key: &str, tint: Tint) {
        if self.tint(id, half, key) == tint {
            return;
        }
        self.tints.entry(id.to_owned()).or_default().get_mut(half).insert(key.to_owned(), tint);
        self.tints = crate::theme::icon::stored(&self.tints);
        self.keep_tints();
    }

    /// Tells `show` the tints, unless a sheet is open: that keeps them once it's done. What they
    /// draw is what the Dock shows from now on (redrawn by [`Self::redraw`] if they weren't yet).
    fn keep_tints(&mut self) {
        if self.tints_held == 0 {
            self.tints_kept = self.tints.clone();
            self.drawn_kept = self.drawn.iter().map(|d| (d.id, d.half, d.svg.clone())).collect();
            (self.show)(IconChange::Tints(&self.tints));
        }
    }

    /// The Customize sheet opens: what it sets is kept only once [`Self::release_tints`] ends it.
    pub fn hold_tints(&mut self) {
        self.tints_held += 1;
    }

    /// A sheet over the tints closed. With none left open, they're kept if they aren't what was
    /// kept last.
    pub fn release_tints(&mut self) {
        self.tints_held = self.tints_held.saturating_sub(1);
        if self.tints_held == 0 && self.tints != self.tints_kept {
            self.keep_tints();
        }
    }

    /// The icons' own settings are `tints` again (a Cancel), kept.
    pub fn put_tints(&mut self, tints: IconSettings) {
        if self.tints != tints {
            self.tints = tints;
            self.keep_tints();
        }
    }

    /// Draws each icon that has settings for the look each half of `looks` shows: one whose SVG is
    /// what it was keeps its image, so an icon is rendered again only when what it's drawn from
    /// changes, and then the image it had shows until the new one is done ([`Drawn`]); one at its
    /// Original is the shipped picture, drawn by nobody.
    pub fn redraw(&mut self, looks: &Looks) {
        let mut drawn = Vec::new();
        for (id, half, svg) in Self::drawings(&self.tints, looks) {
            let before = self.drawn.iter().position(|d| d.id == id && d.half == half);
            let mut next = match before.map(|i| self.drawn.swap_remove(i)) {
                Some(d) if d.svg == svg => d,
                // The old image stays, and a render still running: this SVG waits for it.
                Some(d) => Drawn { svg, queued: true, ..d },
                None => Drawn::new(id, half, svg),
            };
            next.drive(
                self.cache.as_deref(),
                #[cfg(test)]
                &self.started,
            );
            drawn.push(next);
        }
        self.drawn = drawn;
        self.drawn_kept = if self.tints_kept == self.tints {
            self.drawn.iter().map(|d| (d.id, d.half, d.svg.clone())).collect()
        } else {
            Self::drawings(&self.tints_kept, looks)
        };
    }

    /// The SVG of each icon that `tints` draw, in each half, for the look `looks` shows there; an
    /// icon at its Original draws none.
    fn drawings(tints: &IconSettings, looks: &Looks) -> Vec<(&'static str, Appearance, String)> {
        let mut drawn = Vec::new();
        for theme in crate::theme::themes() {
            for icon in theme.icons() {
                for half in Appearance::BOTH {
                    let look = crate::theme::icon::of_theme(*theme, looks.shown(half));
                    let values = tints.get(icon.id).map(|h| h.get(half).clone()).unwrap_or_default();
                    if let Some(svg) = (icon.draw)(&values, look, half) {
                        drawn.push((icon.id, half, svg));
                    }
                }
            }
        }
        drawn
    }

    /// Takes the renders that have finished, once per frame: each shows from now on, and the SVG
    /// waiting behind it, the latest one, starts. Whether an image shown changed.
    pub fn poll_drawn(&mut self) -> bool {
        #[cfg(test)]
        if self.hold_renders {
            return false;
        }
        let mut changed = false;
        for d in &mut self.drawn {
            changed |= d.promote();
            d.drive(
                self.cache.as_deref(),
                #[cfg(test)]
                &self.started,
            );
        }
        changed
    }

    /// Whether any icon is still being rendered or waits to be.
    #[cfg(test)]
    pub fn rendering(&self) -> bool {
        self.drawn.iter().any(|d| d.rendering.is_some() || d.queued)
    }

    /// The SVG the icon `id` is drawn from in `half`, if it's drawn from its settings.
    pub fn drawing(&self, id: &str, half: Appearance) -> Option<&str> {
        self.drawn.iter().find(|d| d.id == id && d.half == half).map(|d| d.svg.as_str())
    }

    /// The image of the icon `id` as `half` shows it: drawn from its settings, or its own.
    pub fn image_in(&self, id: &str, half: Appearance) -> Option<&rune::Image> {
        match self.drawn.iter().find(|d| d.id == id && d.half == half) {
            Some(drawn) => drawn.image.as_ref(),
            None => self.image(id),
        }
    }

    /// Every image drawn from settings, shown or being rendered: for a headless run to wait for.
    pub fn drawn_images(&self) -> impl Iterator<Item = &rune::Image> {
        self.drawn.iter().flat_map(|d| d.image.iter().chain(&d.rendering))
    }

    /// Reads the image files kept: what [`Self::poll`] then takes as they're read. One that can't
    /// be read is no tile, and its half follows the theme.
    pub fn load(&mut self) {
        for id in self.loading.clone() {
            self.loader.request(id);
        }
    }

    /// Reads the image files on threads of their own from now on, `wake` telling the window one
    /// is ready: the window opens at once, whatever their size.
    pub fn load_in_background(&mut self, wake: rune::Waker) {
        self.loader = Loader::background(wake);
    }

    /// Holds the reading of the image files until the loader is released: for a test of what shows
    /// meanwhile.
    #[cfg(test)]
    pub fn hold_loads(&mut self) {
        self.loader = Loader::held();
    }

    #[cfg(test)]
    pub fn release_loads(&mut self) {
        self.loader.release();
    }

    /// Takes what's been read, as each image is: an icon the Dock and the app icon show from now
    /// on, a tile and an image to draw; what can't be one is refused if it was just added, else
    /// it's gone from the tiles and its half follows the theme.
    pub fn poll(&mut self) -> Vec<Arrival> {
        let mut arrived = Vec::new();
        while let Some((id, read)) = self.loader.next() {
            let adding = self.adding.contains(&id);
            let wanted = adding || self.loading.contains(&id);
            self.adding.retain(|a| *a != id);
            self.loading.retain(|l| *l != id);
            // An image removed while it was read, or read twice, is no one's any more.
            if !wanted {
                continue;
            }
            match read {
                Ok(icon) => {
                    self.gone.retain(|g| *g != id);
                    if let Some(manifest) = &mut self.manifest {
                        manifest.add_file(icon.clone());
                    }
                    if let Some(cache) = &self.cache
                        && !self.images.iter().any(|(i, _)| *i == id)
                    {
                        self.images.push((id.clone(), cache.load(icon.bytes.clone())));
                    }
                    #[cfg(any(target_os = "macos", test))]
                    (self.show)(IconChange::Loaded(&icon));
                    if !adding {
                        arrived.push(Arrival::Loaded);
                    }
                    if adding {
                        if !self.added.contains(&id) {
                            self.added.push(id);
                            (self.show)(IconChange::Added(&self.added));
                        }
                        arrived.push(Arrival::Added);
                    }
                }
                Err(why) if adding => arrived.push(Arrival::Refused(why)),
                Err(_) => {
                    arrived.push(Arrival::Gone);
                    self.gone.push(id.clone());
                    self.added.retain(|a| *a != id);
                    self.choice = choice_of(halves(self.choice.as_ref()).map(|half| half.filter(|h| *h != id)));
                }
            }
        }
        arrived
    }

    /// The icon the App icon sheet opened on, as it is now: without the kept images that couldn't
    /// be read since, whose halves follow the theme without the user having changed anything.
    pub fn opened_now(&self, opened: Option<Icons>) -> Option<Icons> {
        choice_of(halves(opened.as_ref()).map(|half| half.filter(|h| !self.gone.contains(h))))
    }

    /// The image `id` is no tile any more: a read of it still on its way applies nothing.
    fn forget(&mut self, id: &str) {
        self.added.retain(|added| added != id);
        self.loading.retain(|loading| loading != id);
    }

    /// The image file `id` names is asked for: read and checked off the main thread, then a tile
    /// ([`Self::poll`]).
    fn add(&mut self, id: String) {
        if self.manifest.as_ref().is_some_and(|m| m.icon(&id).is_some()) {
            // Read already (its tile removed since).
            if !self.added.contains(&id) {
                self.added.push(id);
                (self.show)(IconChange::Added(&self.added));
            }
            return;
        }
        if !self.adding.contains(&id) {
            self.adding.push(id.clone());
            self.loader.request(id);
        }
    }

    /// Follows the theme's icon `theme` from now on; shown at once when it's another.
    pub fn follow(&mut self, theme: Icons) {
        if theme != self.theme {
            self.theme = theme;
            #[cfg(any(target_os = "macos", test))]
            (self.show)(IconChange::Theme(&self.theme));
        }
    }

    /// Decodes each icon to draw, off the main thread: the picker shows them as they come. The
    /// cache stays, for the images a well takes later.
    pub fn load_images(&mut self, cache: Rc<rune::ImageCache>) {
        if let Some(manifest) = &self.manifest {
            self.images = manifest.everyone().map(|icon| (icon.id.clone(), cache.load(icon.bytes.clone()))).collect();
        }
        self.cache = Some(cache);
        for d in &mut self.drawn {
            d.drive(
                self.cache.as_deref(),
                #[cfg(test)]
                &self.started,
            );
        }
    }

    /// What an icon is called: its name, or an image file's before it's read, its file's.
    pub fn name(&self, id: &str) -> String {
        match self.manifest.as_ref().and_then(|m| m.icon(id)) {
            Some(icon) => icon.name.clone(),
            None if id.starts_with(FILE) => crate::platform::app_icon::image_name(id),
            None => id.to_owned(),
        }
    }

    pub fn image(&self, id: &str) -> Option<&rune::Image> {
        self.images.iter().find(|(i, _)| i == id).map(|(_, image)| image)
    }

    /// The id of the icon Follow theme shows in the Appearance `dark` says: the theme's, else the
    /// default's.
    pub fn theme_icon(&self, dark: bool) -> Option<String> {
        let manifest = self.manifest.as_ref()?;
        Some(crate::platform::app_icon::resolve(None, manifest, &self.theme, dark).id.clone())
    }

    /// The icon each Appearance shows now: `[dark, light]`.
    pub fn sides(&self) -> Option<[String; 2]> {
        let manifest = self.manifest.as_ref()?;
        Some([true, false].map(|dark| crate::platform::app_icon::resolve(self.choice.as_ref(), manifest, &self.theme, dark).id.clone()))
    }

    /// What the Dock shows in each half, Light then Dark, as a picture of its own (Linux's dock,
    /// [`crate::platform::dock_icon`]; macOS's drawings, `appkit::drawn`): an icon drawn from the
    /// tints kept (not a sheet's picks until Done), an icon's own image, or the shipped picture of
    /// the default one. `None` while an image the choice names is still being read: until then
    /// its half shows the theme's icon, which isn't worth writing.
    #[cfg(any(target_os = "linux", target_os = "macos", test))]
    pub fn shown(&self) -> Option<[crate::platform::dock_icon::Shown<'_>; 2]> {
        use crate::platform::dock_icon::Shown;
        let manifest = self.manifest.as_ref()?;
        if halves(self.choice.as_ref()).iter().flatten().any(|id| self.loading.contains(id)) {
            return None;
        }
        Some([false, true].map(|dark| {
            let icon = crate::platform::app_icon::resolve(self.choice.as_ref(), manifest, &self.theme, dark);
            let half = Appearance::of(dark);
            match self.drawn_kept.iter().find(|(id, h, _)| *id == icon.id && *h == half) {
                Some((_, _, svg)) => Shown::Drawn(svg),
                None if manifest.is_default(icon) => Shown::Shipped,
                None => Shown::Image(icon),
            }
        }))
    }
}

impl Default for AppIcon {
    /// Nothing to pick from, as without the icons, following a fresh install's look.
    fn default() -> Self {
        Self::new(None, None, crate::theme::preset::Looks::default().app_icons(), |_| {})
    }
}

/// What reading `file` (`gui.json`, or the service's `settings.json`, both in the data dir) reset,
/// if anything: a warning that explains, with Reveal in Finder for the copy of the file as it was,
/// and Open settings ([`open_reset`]) (#72).
pub fn reset_notice(reset: &[String], file: &str) -> Option<Notice> {
    // A theme setting is worded here, by its theme; the rest by `display`.
    // The status bar's line holds no name the user chose (a saved Look Preset's): those are the list's.
    let lines: Vec<String> = reset.iter().map(|name| crate::theme::preset::reset_line(name).unwrap_or_else(|| name.clone())).collect();
    if lines.is_empty() {
        return None;
    }
    // The list names every setting reset, as Settings labels it, a saved Look Preset by its name.
    let names: Vec<String> = reset
        .iter()
        .zip(&lines)
        .map(|(name, line)| crate::theme::preset::reset_label(name).unwrap_or_else(|| display::settings::setting_label(line).to_owned()))
        .collect();
    let copy = proto::files::invalid_copy(&proto::files::data_dir().join(file));
    let name = copy.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let reveal = NoticeAction::reveal(&copy);
    let reset = reset.to_vec();
    let open = NoticeAction::new(display::app::open_settings(), move |s: &mut Phantom| {
        let reset = reset.clone();
        s.settings.post(move |w, _| open_reset(w, &reset));
    });
    Some(
        Notice::warning(display::settings::settings_reset_line())
            .with_listing(display::settings::settings_reset_listing(&names, &name))
            .with_actions(vec![open, reveal]),
    )
}

/// Opens Settings, or raises it, on the tab of the first setting in `reset`, focusing the control of
/// the first one reset there, in the order the tab shows them.
pub fn open_reset(s: &mut SettingsWindow, reset: &[String]) {
    let tab = reset.iter().find_map(|name| tab_of(name));
    open(s);
    if let (Some(sheet), Some(tab)) = (&mut s.sheet, tab) {
        sheet.tab = tab;
        sheet.chip = None;
        sheet.focus = SETTINGS.into_iter().find(|name| tab_of(name) == Some(tab) && reset.iter().any(|r| setting_of(r) == *name));
    }
}

/// Brings Settings to the front; closed, it opens, asking the service for its settings.
pub fn open(s: &mut SettingsWindow) {
    s.window.raise();
    if s.sheet.is_some() {
        return;
    }
    s.sheet = Some(SettingsSheet::new());
    tell(s);
    s.main.post(|s, _| s.service.settings(answer(Row::All)));
}

/// Settings at `tab`, from its tabs or a palette. Another tab takes the focus from the fields the
/// old one drew, as a click on a tab does: Rune drops the focus of a field that leaves the screen
/// in its own copy only, so the field's would stay, unseen (Edit ▸ Undo then says only "Undo"),
/// and take the focus back once its tab shows again. A text row applies its text then
/// ([`follow_focus`]).
pub fn show_tab(s: &mut SettingsWindow, tab: Tab) {
    if let Some(sheet) = &mut s.sheet {
        if sheet.tab != tab {
            unfocus_fields(sheet);
        }
        sheet.tab = tab;
    }
}

/// No text field of the sheet has the focus: the text rows' nor Save as…'s name.
fn unfocus_fields(sheet: &mut SettingsSheet) {
    for row in text_rows() {
        sheet.field_mut(row).expect("a text row has a field").focused = false;
    }
    if let Some(save_as) = &mut sheet.save_as {
        save_as.name.focused = false;
    }
}

/// The sheet over the window closes without Done (⌘W, or Settings going elsewhere: a tab, the App
/// icon's sheet, another preset): a Look Preset's and the Customize sheet drop their changes, as
/// Cancel does (only Done keeps them); the App icon's keeps its picks, as they're made.
pub fn close_over(s: &mut SettingsWindow) {
    presets::cancel(s);
    close_icons(s);
    customize::cancel(s);
}

/// ⌘W or Escape: the window closes ([`closed`]).
pub fn close(s: &mut SettingsWindow) {
    closed(s);
    s.window.close();
}

/// ⌘W and File ▸ Close Window: the front-most thing closes, a sheet over the window first
/// ([`close_over`]: it discards), then, on the next ⌘W, the window.
pub fn close_front(s: &mut SettingsWindow) {
    if s.sheet.as_ref().is_some_and(SettingsSheet::over) { close_over(s) } else { close(s) }
}

/// The window closed, also by its close button: the field being edited is applied first.
pub fn closed(s: &mut SettingsWindow) {
    // The palette goes with the window, its preview with it.
    super::palette::close(s);
    // A Look Preset's sheet and the Customize sheet drop what was done in them, as Cancel does;
    // the App icon's sheet keeps its picks.
    close_over(s);
    leave_all(s);
    s.sheet = None;
    tell(s);
    // A saved preset's sheet goes with it, and so does its preview.
    presets::preview(s);
}

/// The window lost the front, to the main window or another app: that leaves the field being edited,
/// which applies it (#254), so whatever the other window does next comes after it.
pub fn left_window(s: &mut SettingsWindow) {
    leave_all(s);
}

/// What Settings tells the main window of itself, for its menus (#789): one value, posted whole
/// when it changes ([`tell`]), so no fact is told on one side and forgotten on the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Told {
    /// Settings shows: the Window menu lists it.
    pub shown: bool,
    /// A field of Settings has the focus: Edit is the field's own there.
    pub field: bool,
    /// Settings' palette has something to offer: View ▸ Command Palette… is enabled by it while
    /// Settings is in front.
    pub palette: bool,
    /// A field of Settings is being edited: ⌘Z there is the field's own
    /// ([`crate::changes::menu_title`]).
    pub editing: bool,
}

impl Told {
    /// What there is to tell of `s` now.
    fn of(s: &SettingsWindow) -> Told {
        let field = s.palette.is_open()
            || s.sheet.as_ref().is_some_and(|sheet| {
                let row = sheet.text_rows().into_iter().any(|row| sheet.field(row).is_some_and(|f| f.focused));
                row || sheet.save_as.as_ref().is_some_and(|save| save.name.focused)
            });
        Told {
            shown: s.sheet.is_some(),
            field,
            palette: super::palette::opens(s),
            editing: s.sheet.as_ref().is_some_and(|sheet| sheet.editing(&s.looks.borrow(), &s.saved)),
        }
    }
}

/// Called before every frame, and as Settings opens and closes: tells the main window what it
/// should know of Settings ([`Told`]), when that changed.
pub fn tell(s: &mut SettingsWindow) {
    let told = Told::of(s);
    if told != s.told {
        s.told = told;
        s.main.post(move |s, _| s.settings_told = told);
    }
}

/// What a text field's text is, once it's a value.
enum Change {
    Send(Setting),
    Color(Rgb),
}

/// A row's text field as a change: what's to be made of it, or why its text can't be.
fn change_of(sheet: &SettingsSheet, row: Row) -> Option<Result<Change, String>> {
    let text = &sheet.field(row)?.text;
    Some(match row {
        Row::Service(name) => {
            let field = service(name).field()?;
            (field.parse)(text).map(Change::Send).map_err(|problem| display::value_problem(problem).to_owned())
        }
        Row::Color(..) => Rgb::parse(text).map(Change::Color).ok_or_else(|| display::settings::not_a_color().to_owned()),
        Row::All | Row::PresetName | Row::Image => return None,
    })
}

/// Makes the change: sent to the service, or set in the theme.
fn apply(s: &mut SettingsWindow, row: Row, change: Change) {
    match (change, row) {
        (Change::Send(setting), _) => send_field(s, setting),
        (Change::Color(rgb), Row::Color(side, key)) => {
            if let Some(sheet) = &mut s.sheet {
                sheet.refused.retain(|r| r.row != row);
                if let Some(editor) = sheet.editor_mut() {
                    if let Some(field) = editor.color_mut(side, key) {
                        field.text = TextEdit::new(rgb.hex());
                    }
                    if let Some(picker) = editor.picker.as_mut().filter(|p| p.side == side && p.key == key) {
                        picker.at = Okhsl::of(rgb.color());
                    }
                }
            }
            set_theme(s, side, key, Value::Color(Some(rgb)));
        }
        (Change::Color(_), _) => {}
    }
}

/// Return in a text field: its value applied, or why it can't be, under its row, the text kept.
pub fn submit(s: &mut SettingsWindow, row: Row) {
    let Some(sheet) = &mut s.sheet else { return };
    match change_of(sheet, row) {
        Some(Ok(change)) => apply(s, row, change),
        Some(Err(why)) => sheet.refuse(row, why),
        None => {}
    }
}

/// Sends the port field's port, or says why its text isn't one.
pub fn submit_port(s: &mut SettingsWindow) {
    submit(s, Row::Service(SettingName::ListenPort));
}

/// Sets a color field's color, or says why its text isn't one.
pub fn submit_color(s: &mut SettingsWindow, side: Side, key: &'static str) {
    submit(s, Row::Color(side, key));
}

/// Called before every frame: a text field that had the focus and hasn't now (Tab, a click
/// elsewhere) applies its text (#254).
pub fn follow_focus(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    let now: Vec<Row> = sheet.text_rows().into_iter().filter(|&row| sheet.field(row).is_some_and(|f| f.focused)).collect();
    let left: Vec<Row> = sheet.had_focus.iter().copied().filter(|row| !now.contains(row)).collect();
    sheet.had_focus = now;
    for row in left {
        leave(s, row);
    }
}

/// The focus leaves every text field, as closing the sheet or another window coming to the front
/// takes it (a tab switch or a click elsewhere takes it first, and [`follow_focus`] sees that).
fn leave_all(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    let rows: Vec<Row> = sheet
        .text_rows()
        .into_iter()
        .filter(|&row| sheet.had_focus.contains(&row) || sheet.field(row).is_some_and(|f| f.focused))
        .collect();
    sheet.had_focus.clear();
    for row in rows {
        if let Some(sheet) = &mut s.sheet
            && let Some(field) = sheet.field_mut(row)
        {
            field.focused = false;
        }
        leave(s, row);
    }
}

/// `row`'s field lost the focus: its text is applied. Text that's what's stored, or sent and not
/// answered yet, does nothing. Text that can't be used isn't kept: the stored one comes back, with
/// why under the row, as Return words it.
fn leave(s: &mut SettingsWindow, row: Row) {
    let Some(sheet) = &mut s.sheet else { return };
    let (Some(stored), Some(field)) = (sheet.stored_text(row, &s.looks.borrow(), &s.saved), sheet.field(row)) else { return };
    if field.text == stored || sheet.waiting.iter().any(|w| Row::Service(w.name()) == row) {
        return;
    }
    // What's refused already (Return in it, or the service) isn't sent again.
    let refused = sheet.refused(row).map(str::to_owned);
    let change = match refused {
        Some(why) => Err(why),
        None => change_of(sheet, row).expect("a text row has a change"),
    };
    match change {
        Ok(change) => apply(s, row, change),
        Err(why) => sheet.put_back(row, stored, why),
    }
}

/// Escape: in a field being edited, its text goes, the stored value shows again, and the field
/// keeps the focus; else the Look Preset's sheet closes; else Save as…, on its tab, is cancelled (its
/// question first, back to the name). Whether it did one; else Escape closes the window.
pub fn escape(s: &mut SettingsWindow) -> bool {
    let Some(sheet) = &mut s.sheet else { return false };
    if let Some(row) = sheet.edited(&s.looks.borrow(), &s.saved) {
        // Save as…'s name has nothing stored: it's cancelled.
        if row == Row::PresetName {
            sheet.save_as = None;
            sheet.refused.retain(|r| r.row != row);
            return true;
        }
        let stored = sheet.stored_text(row, &s.looks.borrow(), &s.saved).unwrap_or_default();
        let mut field = TextEdit::new(stored);
        field.focused = true;
        *sheet.field_mut(row).expect("a text row has a field") = field;
        sheet.refused.retain(|r| r.row != row);
        return true;
    }
    // An open picker closes first.
    if sheet.editor().is_some_and(|e| e.picker.is_some()) {
        close_picker(s);
        return true;
    }
    // A Look Preset's sheet is cancelled; the App icon's closes.
    let close: Option<fn(&mut SettingsWindow)> = sheet.over.as_ref().map(|over| match over {
        Over::Look(_) => presets::cancel,
        Over::Icons(_) => close_icons,
        Over::Customize(_) => customize::escape,
    });
    if let Some(close) = close {
        close(s);
        return true;
    }
    // Save as… shows on its tab only.
    match sheet.save_as.as_mut().filter(|_| sheet.tab == Tab::Appearance) {
        Some(save_as) if save_as.replace.is_some() => {
            save_as.replace = None;
            save_as.name.focused = true;
        }
        Some(_) => {
            sheet.save_as = None;
            sheet.refused.retain(|r| r.row != Row::PresetName);
        }
        None => return false,
    }
    true
}

impl SettingsSheet {
    /// `row`'s field shows `stored` again, with `why` the text wasn't used under it.
    fn put_back(&mut self, row: Row, stored: String, why: String) {
        if let Some(field) = self.field_mut(row) {
            *field = TextEdit::new(stored.clone());
        }
        self.refused.retain(|r| r.row != row);
        self.refused.push(Refused { row, text: stored, message: why });
    }
}

/// A field's [`Reset`] pressed: the port's Pick automatically lets the service pick the port, which
/// it keeps until another program takes it.
pub fn reset(s: &mut SettingsWindow, reset: Reset) {
    ask(s, (reset.to)());
}

/// Flips the setting from what its switch shows, so a second toggle before the first is answered
/// asks the opposite of the first.
pub fn toggle(s: &mut SettingsWindow, switch: Switch) {
    let Some(on) = s.sheet.as_ref().and_then(|sheet| sheet.switch(switch)) else { return };
    ask(s, switch.set(!on));
}

/// Asks for a folder, starting at the current one, and sets it as the default destination.
pub fn choose_folder(s: &mut SettingsWindow, tx: &mut Tx) {
    let Some(sheet) = &s.sheet else { return };
    let current = sheet.service.as_ref().and_then(|settings| settings.default_destination.clone());
    let directory = current.map(|folder| folder.into_path_buf()).or_else(downloads);
    let options = FileDialogOptions { title: display::settings::default_folder_title().into(), directory, ..Default::default() };
    tx.open_folder(options, |s: &mut SettingsWindow, chosen, _| {
        let folder = match chosen {
            Ok(Some(folder)) => client::absolute(&folder).map_err(|e| format!("{e:#}")),
            Ok(None) => return,
            Err(e) => Err(display::app::cant_ask_for_folder(e)),
        };
        match folder {
            Ok(folder) => ask(s, Setting::DefaultDestination(Some(folder))),
            Err(why) => {
                if let Some(sheet) = &mut s.sheet {
                    sheet.refuse(Row::Service(SettingName::DefaultDestination), display::sentence(&why));
                }
            }
        }
    });
}

/// No default destination: every add asks where.
pub fn clear_folder(s: &mut SettingsWindow) {
    ask(s, Setting::DefaultDestination(None));
}

/// Shows and keeps `choice`; `None` follows the theme. Another than chosen is a change to undo.
pub fn choose_icon(s: &mut SettingsWindow, choice: Option<Icons>) {
    follow_focus(s);
    if choice != s.app_icon.choice {
        let words = icon_change_words(&s.app_icon, s.app_icon.choice.as_ref(), choice.as_ref());
        let was = crate::changes::Was::Icon(s.app_icon.choice.clone(), words);
        app_changed(s, was);
    }
    show_icon(s, choice);
}

/// What Edit ▸ Undo calls a change of the App icon from `old` to `new`: "App icon: Dark Hour →
/// Memento Mori".
fn icon_change_words(icon: &AppIcon, old: Option<&Icons>, new: Option<&Icons>) -> String {
    display::settings::app_icon_change(&icon_full_name(icon, old), &icon_full_name(icon, new))
}

/// An app setting changed, from `was`: a change ⌘Z takes back, on the main window's list.
pub(crate) fn app_changed(s: &SettingsWindow, was: crate::changes::Was) {
    s.main.post(move |s, _| crate::changes::app_changed(s, was));
}

/// ⌘Z undid an app setting, which was `was`: it's back, shown here at its control, opened if
/// Settings was closed, and the status bar tells what it went back to. A theme setting shows in
/// the sheet of the Look Preset it's of, opened if it was closed.
///
/// `sheet` is the number of the sheet it was a step of, if it was one's. A step of a sheet
/// (a Look Preset's editor, Customize, the App icon's) whose sheet has ended since the ⌘Z was pressed is dropped: the sheet
/// settled everything as it ended ([`crate::changes::session`]), and what was done here since is
/// not this step's to change.
pub fn undo_app(s: &mut SettingsWindow, was: crate::changes::Was, sheet: Option<u64>, tx: &mut Tx) {
    use crate::changes::Was;
    let ended = sheet.is_some_and(|id| open_sheet(s) != Some(id));
    if ended && matches!(was, Was::Theme { .. } | Was::Tints(_) | Was::Icon(..)) {
        return;
    }
    let told = match was {
        Was::Icon(choice, _) => {
            // The App icon's sheet, open, shows the pick it went back to and stays open: ⌘Z in it
            // is its own, as in a Look Preset's editor. Any other sheet ends first, as going
            // elsewhere ends it, so what it puts back isn't put over the undo, and a ⌘Z pressed
            // just before it opened isn't lost.
            let icons_open = s.sheet.as_ref().is_some_and(|sheet| sheet.icons().is_some());
            if !icons_open {
                close_over(s);
            }
            let undone = icon_name(&s.app_icon, s.app_icon.choice.as_ref());
            show_icon(s, choice.clone());
            if icons_open {
                s.window.raise();
            } else {
                show_setting(s, "app_icon", Some(tx));
            }
            Notice::setting_undone(display::settings::setting_short("app_icon"), &undone, &icon_name(&s.app_icon, choice.as_ref()))
        }
        Was::Theme { key, label, was, target, side } => {
            let value = |presets: &Presets| presets.get(&target).map(|p| theme_value(p, side, key)).unwrap_or_default();
            let undone = value(&Presets::of(&s.looks.borrow(), &s.saved));
            let back = value(&was);
            restore(s, was);
            // A saved Look Preset's name is the user's: the list's, not the line's.
            let (named, of) = match &target {
                Target::Active => (theme_named(label, side), None),
                Target::Saved(name) => (display::settings::of_a_saved_preset(&theme_named(label, side)), Some(name.as_str().to_owned())),
            };
            presets::show_setting(s, target, key, side, tx);
            // A restore changed many settings: nothing one value tells.
            let told = match key {
                RESTORE => Notice::new(display::settings::setting_undone_short(&named)).brief(),
                _ => Notice::setting_undone(&named, &undone, &back),
            };
            match of {
                Some(preset) => {
                    Notice { more: told.more.map(|list| list.then(vec![crate::notice::Line::Muted(format!("In {preset}"))])), ..told }
                }
                None => told,
            }
        }
        // It shows at the Look Presets: the sheet open by then (a ⌘Z pressed just before it opened
        // comes back after) ends first, as going elsewhere ends it, so what it puts back isn't
        // put over the undo.
        Was::Presets(was, change) => {
            close_over(s);
            restore(s, was);
            presets::show_change(s, &change, tx);
            Notice::new(display::settings::look_preset_undone()).brief().with_names(change.words())
        }
        // An editor's Done: the Look Presets as it opened on them, shown at the Look Presets.
        Was::Edit(was, target) => {
            close_over(s);
            restore(s, was);
            show_setting(s, presets::SETTING, Some(tx));
            // A saved Look Preset's name is the user's: the list's, not the line's.
            match &target {
                Target::Active => Notice::new(display::settings::setting_undone_short(&crate::changes::edit_words(&target))).brief(),
                Target::Saved(name) => Notice::new(display::settings::setting_undone_short(&display::settings::of_a_saved_preset("Edit")))
                    .brief()
                    .with_names(name.as_str()),
            }
        }
        // The App icon's colors back to `was`: Customize, open, shows them and stays open (⌘Z in it
        // is its own); else Settings shows them at the App icon's row.
        Was::Tints(was) => {
            s.app_icon.put_tints(was);
            s.app_icon.redraw(&s.looks.borrow());
            if s.sheet.as_ref().is_some_and(|sheet| sheet.customize().is_some()) {
                customize::refresh(s);
                s.window.raise();
            } else {
                show_setting(s, "app_icon", Some(tx));
            }
            Notice::new(display::settings::setting_undone_short(display::settings::setting_short("app_icon_settings"))).brief()
        }
    };
    s.main.post(move |s, _| s.bar.tell(told));
}

/// The service undid a change of `name`: the settings it answered with, its row showing the value
/// it went back to, and Settings at it, opened if it was closed.
pub fn undone(s: &mut SettingsWindow, name: SettingName, settings: Settings, tx: &mut Tx) {
    if let Some(sheet) = &mut s.sheet {
        sheet.observe(settings.clone());
        sheet.answered_undo(name, settings);
    }
    show_setting(s, name.key(), Some(tx));
}

/// Shows and keeps `choice`, as an undo does.
pub fn show_icon(s: &mut SettingsWindow, choice: Option<Icons>) {
    (s.app_icon.show)(IconChange::Chose(choice.as_ref()));
    s.app_icon.choice = choice;
}

/// The Active Look Preset and the saved ones back to `was`, as an undo does: each look it changes
/// rebuilt and kept, the App icon the looks give shown, and the fields showing the values they went
/// back to, whatever was typed in them. A saved preset's sheet whose preset is gone closes.
pub fn restore(s: &mut SettingsWindow, was: Presets) {
    for appearance in Appearance::BOTH {
        s.looks.borrow_mut().set(appearance, was.active.get(appearance).clone());
    }
    s.saved.set(was.saved);
    if let Some(sheet) = &mut s.sheet {
        if let Some(edit) = sheet.edit_mut() {
            edit.editor.colors.clear();
            edit.editor.refocus |= edit.editor.picker.take().is_some();
        }
        sheet.refused.retain(|r| !matches!(r.row, Row::Color(..)));
        // A saved preset that's gone has its sheet closed.
        if let Some(Target::Saved(name)) = sheet.target()
            && s.saved.get(name).is_none()
        {
            sheet.over = None;
            s.looks.borrow_mut().release();
            s.saved.release();
            s.main.post(|s, _| crate::changes::sheet_dropped(s));
        }
    }
    looks_changed(s);
}

/// How many characters of an icon's name [`icon_name`] shows when it names two.
const NAME_CHARS: usize = 24;

/// What the App icon `choice` is called: a designed pair's name; an icon's, when both halves show
/// it; else both, "Light · Dark" (the Light's first), each shortened in the middle when long.
/// "Follow theme" is a name like any other.
pub fn icon_name(icon: &AppIcon, choice: Option<&Icons>) -> String {
    named(icon, choice, NAME_CHARS)
}

/// [`icon_name`] with nothing shortened: what the row's caption says on hover.
pub fn icon_full_name(icon: &AppIcon, choice: Option<&Icons>) -> String {
    named(icon, choice, usize::MAX)
}

fn named(icon: &AppIcon, choice: Option<&Icons>, chars: usize) -> String {
    let manifest = icon.manifest.as_ref();
    let name = |id: &str| match id {
        FOLLOW => display::settings::follow_theme().to_owned(),
        id => icon.name(id),
    };
    match choice {
        None => display::settings::follow_theme().into(),
        Some(icons) if let Some(pair) = manifest.and_then(|m| m.pairs().iter().find(|p| p.icons() == *icons)) => pair.name.clone(),
        Some(Icons::One { icon }) => name(icon),
        Some(Icons::Pair { dark, light }) if dark == light => name(light),
        Some(Icons::Pair { dark, light }) => {
            let short = |id: &str| crate::ui::shorten_middle(&name(id), |t| t.chars().count() <= chars);
            display::settings::icon_pair(&short(light), &short(dark))
        }
    }
}

/// The theme setting `key`'s value in `preset` on `side` (Light's, for both), as an undo tells it:
/// a choice's label, on or off, a color's hex. Split, the side's in the setting's name
/// ([`theme_named`]).
pub fn theme_value(preset: &LookPreset, side: Side, key: &str) -> String {
    let look = preset.get(side.appearances()[0]);
    if key == THEME {
        return look.theme.name().to_owned();
    }
    let Some((setting, value)) = look.settings.iter().find(|(s, _)| s.key == key) else { return String::new() };
    match (&setting.kind, value) {
        (crate::theme::setting::Kind::Choice { choices, .. }, Value::Choice(id)) => {
            choices.iter().find(|c| c.id == id).map_or(id, |c| c.label).to_owned()
        }
        (_, Value::Toggle(on)) => if on { "on" } else { "off" }.to_owned(),
        (_, Value::Color(_)) => shown_color(preset, side, key).map(Rgb::hex).unwrap_or_default(),
        (_, Value::Choice(id)) => id.to_owned(),
    }
}

/// A theme setting `label`, as an undo set on `side` tells it: "Tone"; split, "Tone (Light)".
pub fn theme_named(label: &str, side: Side) -> String {
    match side {
        Side::Both => label.to_owned(),
        Side::Only(appearance) => display::settings::theme_named(label, appearance.label()),
    }
}

/// Sets the theme setting `key` to `value` in the Theme Looks of `side` of what the sheet edits,
/// each of whose theme has it: the Active look (rebuilding the look of each half it changes, kept,
/// and showing the App icon the looks now give) or a saved preset (kept, and shown in its preview).
/// Set in one half's column, its row stays split.
pub fn set_theme(s: &mut SettingsWindow, side: Side, key: &'static str, value: Value) {
    follow_focus(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    change_theme(s, target, side, key, value);
}

/// [`set_theme`] for the Active look, whichever sheet is open, or none: the command palette's
/// (#434). An open sheet of a saved preset keeps its preview.
pub fn set_active_theme(s: &mut SettingsWindow, side: Side, key: &'static str, value: Value) {
    follow_focus(s);
    change_theme(s, Target::Active, side, key, value);
}

/// `preset` with the theme setting `key` set to `value` in `side`'s halves.
pub fn with_theme_value(mut preset: LookPreset, side: Side, key: &'static str, value: Value) -> LookPreset {
    for &appearance in side.appearances() {
        preset.get_mut(appearance).settings.set(key, value);
    }
    preset
}

/// `preset` with the theme `id` in `side`'s halves: each half that shows another theme starts at
/// that theme's settings as a fresh install has them for that half (its defaults where a fresh
/// install's half is another theme).
pub fn with_theme(mut preset: LookPreset, side: Side, id: &str) -> LookPreset {
    let Some(theme) = crate::theme::find(id) else { return preset };
    let fresh = LookPreset::fresh();
    for &appearance in side.appearances() {
        if preset.get(appearance).theme.id() == theme.id() {
            continue;
        }
        *preset.get_mut(appearance) = crate::theme::ThemeLook { theme, settings: default_settings(&fresh, appearance, theme) };
    }
    preset
}

fn change_theme(s: &mut SettingsWindow, target: Target, side: Side, key: &'static str, value: Value) {
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let Some(mut preset) = was.get(&target).cloned() else { return };
    let label =
        side.appearances().iter().find_map(|a| preset.get(*a).settings.iter().find(|(st, _)| st.key == key)).map(|(st, _)| st.label);
    preset = with_theme_value(preset, side, key, value);
    keep_edited(s, &target, preset);
    let shown = s.sheet.as_ref().is_some_and(|sheet| sheet.target() == Some(&target));
    if let (Side::Only(_), true, Some(editor)) = (side, shown, s.sheet.as_mut().and_then(|sheet| sheet.editor_mut())) {
        editor.split.insert(key);
    }
    // Its field shows what was set, keeping the focus: a focused field keeps its text through a
    // change ([`Editor::show_colors`]), and older text left there (an undo focuses the
    // field) would be applied over the set as the field is left, by Done too (#653).
    if shown {
        refresh_field(s, side, key);
    }
    if let Some(label) = label {
        edited(s, was, target, side, key, label);
    }
}

/// The looks may have changed: the App icon follows the Active look, the color fields show what
/// they hold, and a saved preset's sheet shows it over both windows. The main window draws in them
/// once it runs what's posted with the change: the change itself, for the undo list, or what its
/// undo went back to, for the status bar.
fn looks_changed(s: &mut SettingsWindow) {
    let icons = s.looks.borrow().app_icons();
    s.app_icon.follow(icons);
    s.app_icon.redraw(&s.looks.borrow());
    let presets = Presets::of(&s.looks.borrow(), &s.saved);
    if let Some(sheet) = &mut s.sheet {
        let preset = sheet.target().and_then(|t| presets.get(t).cloned());
        if let (Some(editor), Some(preset)) = (sheet.editor_mut(), preset) {
            editor.show_colors(&preset);
            // A refusal goes with its field: a new one in its place was refused nothing.
            let shown: Vec<Row> = editor.colors.iter().map(|f| Row::Color(f.side, f.key)).collect();
            sheet.refused.retain(|r| !matches!(r.row, Row::Color(..)) || shown.contains(&r.row));
        }
    }
    presets::preview(s);
}

/// The key a change of a half's theme is undone by, and its name.
pub const THEME: &str = "theme";
/// `preset` is now what the sheet's `target` holds: the Active look's halves (each look it changes
/// rebuilt and kept), or the saved preset's (kept).
fn keep_edited(s: &mut SettingsWindow, target: &Target, preset: LookPreset) {
    match target {
        Target::Active => {
            for appearance in Appearance::BOTH {
                s.looks.borrow_mut().set(appearance, preset.get(appearance).clone());
            }
        }
        Target::Saved(name) => {
            let list = s
                .saved
                .list()
                .iter()
                .map(|p| if p.name == *name { SavedPreset { preset: preset.clone(), ..p.clone() } } else { p.clone() });
            s.saved.set(list.collect());
        }
    }
}

/// After an edit in the sheet: the looks shown again, and, if the Look Presets aren't `was` any
/// more, a change ⌘Z takes back, named `label`.
fn edited(s: &mut SettingsWindow, was: Presets, target: Target, side: Side, key: &'static str, label: &'static str) {
    let changed = Presets::of(&s.looks.borrow(), &s.saved) != was;
    looks_changed(s);
    if changed {
        app_changed(s, crate::changes::Was::Theme { key, label, was, target, side });
    }
}

/// A row's Split: a control in each half's column from now on.
pub fn split_row(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.split.insert(key);
        editor.menu = None;
    }
    looks_changed(s);
}

/// A row's Join: one control for both halves, the Light one's value (theme, for the Theme
/// row, one theme in both halves) copied into the Dark one where they differ, a change ⌘Z takes
/// back. With a different theme in each half no row has a Join: nothing joins.
pub fn join_row(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    let Some(preset) = Presets::of(&s.looks.borrow(), &s.saved).get(&target).cloned() else { return };
    let light = preset.light.theme.id();
    match (key, light == preset.dark.theme.id()) {
        (_, false) => return,
        (THEME, true) => {}
        (_, true) => {
            // A color as it shows: one following its base in Light is copied as the color it is.
            let Some(value) = preset.light.settings.get(key).map(|v| v.shown(key, &preset.light.resolved())) else { return };
            if preset.dark.settings.get(key).map(|v| v.shown(key, &preset.dark.resolved())) != Some(value) {
                set_theme(s, Side::Only(Appearance::Dark), key, value);
            }
        }
    }
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.split.remove(key);
    }
    looks_changed(s);
}

/// The pop-up of row `key` on `side` (the Theme row's, or a setting shown as a dropdown),
/// opened or closed; one is open at a time.
pub fn toggle_menu(s: &mut SettingsWindow, key: &'static str, side: Side) {
    follow_focus(s);
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.menu = if editor.menu == Some((key, side)) { None } else { Some((key, side)) };
    }
}

pub fn close_menu(s: &mut SettingsWindow) {
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.menu = None;
    }
}

/// What the color setting `key` on `side` of `preset` shows: set by hand, that; else what its
/// theme works it out to be.
pub fn shown_color(preset: &LookPreset, side: Side, key: &str) -> Option<Rgb> {
    let look = preset.get(side.appearances()[0]);
    match look.settings.get(key)? {
        Value::Color(Some(rgb)) => Some(rgb),
        Value::Color(None) => look.resolved().color(key),
        Value::Toggle(_) | Value::Choice(_) => None,
    }
}

/// A section that folds, opened or closed.
pub fn toggle_section(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut())
        && !editor.open.remove(key)
    {
        editor.open.insert(key);
    }
}

/// A color's swatch pressed: its picker opens beside it, its hex field focused (any other closes).
pub fn open_picker(s: &mut SettingsWindow, side: Side, key: &'static str) {
    close_picker(s);
    let Some(sheet) = &mut s.sheet else { return };
    let Some(preset) = sheet.target().and_then(|t| Presets::of(&s.looks.borrow(), &s.saved).get(t).cloned()) else { return };
    let Some(rgb) = shown_color(&preset, side, key) else { return };
    let Some(editor) = sheet.editor_mut() else { return };
    editor.menu = None;
    editor.picker = Some(Picker { side, key, at: Okhsl::of(rgb.color()), drag: None });
    // The field shows what's stored now, so closing without a change sets nothing by hand.
    if let Some(field) = editor.color_mut(side, key) {
        field.text = TextEdit::new(rgb.hex());
        field.text.focused = true;
    }
}

/// The picker closes (Escape, a press outside): its hex field is left, so what's typed in it is
/// applied as a field losing the focus applies it.
pub fn close_picker(s: &mut SettingsWindow) {
    let Some(picker) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()).and_then(|e| e.picker.take()) else { return };
    let row = Row::Color(picker.side, picker.key);
    if let Some(sheet) = &mut s.sheet {
        let focused = sheet.had_focus.contains(&row) || sheet.field(row).is_some_and(|f| f.focused);
        sheet.had_focus.retain(|r| *r != row);
        if let Some(field) = sheet.field_mut(row) {
            field.focused = false;
        }
        if focused {
            leave(s, row);
        }
    }
}

/// Escape in the open picker: a hex being typed goes, what's stored showing again; else the picker
/// closes. Rune hands a modal Escape before its field sees it.
pub fn escape_picker(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    let Some(row) = sheet.editor().and_then(|e| e.picker.as_ref()).map(|p| Row::Color(p.side, p.key)) else { return };
    let stored = sheet.stored_text(row, &s.looks.borrow(), &s.saved);
    // Rune may have taken the focus from the field already: what's typed is what's checked.
    if let (Some(stored), Some(field)) = (stored, sheet.field_mut(row))
        && field.text != stored
    {
        let mut back = TextEdit::new(stored);
        back.focused = true;
        *field = back;
        sheet.refused.retain(|r| r.row != row);
        return;
    }
    close_picker(s);
}

/// A pick in the open picker: the color, set by hand as the pointer goes down and moves, shown at
/// once; the drag one step of Undo as it comes up; one called off puts back what was there.
pub fn pick(s: &mut SettingsWindow, pick: Pick) {
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    let Some(picker) = s.sheet.as_ref().and_then(|sheet| sheet.editor()).and_then(|e| e.picker.as_ref()) else { return };
    let (side, key) = (picker.side, picker.key);
    let now = Presets::of(&s.looks.borrow(), &s.saved);
    match pick {
        Pick::Down(at) => {
            if let Some(d) = picker_drag(s) {
                *d = Some(now);
            }
            pick_live(s, &target, side, key, at);
        }
        Pick::Move(at) => pick_live(s, &target, side, key, at),
        Pick::Up(at) => {
            pick_live(s, &target, side, key, at);
            let was = picker_drag(s).and_then(Option::take);
            let label = setting_label(&now, &target, side, key);
            if let (Some(was), Some(label)) = (was, label) {
                edited(s, was, target, side, key, label);
            }
        }
        Pick::Cancelled => {
            if let Some(was) = picker_drag(s).and_then(Option::take)
                && let Some(preset) = was.get(&target).cloned()
            {
                keep_edited(s, &target, preset);
                refresh_field(s, side, key);
                looks_changed(s);
            }
        }
    }
}

/// The drag the open picker is in the middle of.
fn picker_drag(s: &mut SettingsWindow) -> Option<&mut Option<Presets>> {
    Some(&mut s.sheet.as_mut()?.editor_mut()?.picker.as_mut()?.drag)
}

/// The label of the theme setting `key` on `side` of what `presets` hold for `target`.
fn setting_label(presets: &Presets, target: &Target, side: Side, key: &str) -> Option<&'static str> {
    let preset = presets.get(target)?;
    side.appearances().iter().find_map(|a| preset.get(*a).settings.iter().find(|(st, _)| st.key == key)).map(|(st, _)| st.label)
}

/// `at` set by hand as the color of `key` on `side`, shown at once, its field showing its hex; no
/// step of Undo of its own (the drag's is taken as it ends).
fn pick_live(s: &mut SettingsWindow, target: &Target, side: Side, key: &'static str, at: Okhsl) {
    let Some(mut preset) = Presets::of(&s.looks.borrow(), &s.saved).get(target).cloned() else { return };
    let rgb = Rgb::of(at.color());
    for &appearance in side.appearances() {
        preset.get_mut(appearance).settings.set(key, Value::Color(Some(rgb)));
    }
    keep_edited(s, target, preset);
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| r.row != Row::Color(side, key));
        if let Some(editor) = sheet.editor_mut() {
            if let Side::Only(_) = side {
                editor.split.insert(key);
            }
            if let Some(picker) = editor.picker.as_mut() {
                picker.at = at;
            }
            if let Some(field) = editor.color_mut(side, key) {
                let focused = field.text.focused;
                field.text = TextEdit::new(rgb.hex());
                field.text.focused = focused;
            }
        }
    }
    looks_changed(s);
}

/// The field of `key` on `side` shows what's stored again, and the picker's markers with it.
fn refresh_field(s: &mut SettingsWindow, side: Side, key: &'static str) {
    let Some(sheet) = &mut s.sheet else { return };
    let Some(preset) = sheet.target().and_then(|t| Presets::of(&s.looks.borrow(), &s.saved).get(t).cloned()) else { return };
    let Some(rgb) = shown_color(&preset, side, key) else { return };
    sheet.refused.retain(|r| r.row != Row::Color(side, key));
    let Some(editor) = sheet.editor_mut() else { return };
    if let Some(field) = editor.color_mut(side, key) {
        let focused = field.text.focused;
        field.text = TextEdit::new(rgb.hex());
        field.text.focused = focused;
    }
    if let Some(picker) = editor.picker.as_mut().filter(|p| p.side == side && p.key == key) {
        picker.at = Okhsl::of(rgb.color());
    }
}

/// Follow <Base> on a color set by hand, or Reset on a base: it follows again, a change ⌘Z takes
/// back.
pub fn follow_color(s: &mut SettingsWindow, side: Side, key: &'static str) {
    set_theme(s, side, key, Value::Color(None));
}

/// What a color setting's button says: "Follow <Base>" for one that follows a base, "Reset" for
/// one that's the theme's own.
pub fn follow_label(setting: &crate::theme::setting::Setting, of: &[crate::theme::setting::Setting]) -> String {
    match setting.kind {
        Kind::Color { follows: Some(base) } => {
            format!("Follow {}", of.iter().find(|s| s.key == base).map_or(base, |s| s.label))
        }
        Kind::Color { follows: None } | Kind::Toggle { .. } | Kind::Choice { .. } => "Reset".to_owned(),
    }
}

/// The theme `id` chosen in the Theme pop-up of `side`: each of its halves that shows another
/// theme starts at that theme's settings as a fresh install has them for that half (its defaults
/// where a fresh install's half is another theme), a change ⌘Z takes back. Chosen for one half
/// alone, the Theme row stays split.
pub fn choose_theme(s: &mut SettingsWindow, side: Side, id: &str) {
    follow_focus(s);
    close_menu(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    change_theme_id(s, target, side, id);
}

/// [`choose_theme`] for the Active look, whichever sheet is open, or none: the command palette's.
pub fn choose_active_theme(s: &mut SettingsWindow, side: Side, id: &str) {
    follow_focus(s);
    change_theme_id(s, Target::Active, side, id);
}

fn change_theme_id(s: &mut SettingsWindow, target: Target, side: Side, id: &str) {
    if crate::theme::find(id).is_none() {
        return;
    }
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let Some(preset) = was.get(&target).cloned() else { return };
    let preset = with_theme(preset, side, id);
    keep_edited(s, &target, preset);
    if let (Side::Only(_), Some(editor)) = (side, s.sheet.as_mut().and_then(|sheet| sheet.editor_mut())) {
        editor.split.insert(THEME);
    }
    edited(s, was, target, side, THEME, display::settings::theme());
}

/// `theme`'s settings as a fresh install has them for `appearance`: its default look's where that
/// half shows `theme`, else the theme's defaults.
fn default_settings(fresh: &LookPreset, appearance: Appearance, theme: &'static dyn crate::theme::Theme) -> crate::theme::setting::Values {
    match fresh.get(appearance) {
        look if look.theme.id() == theme.id() => look.settings.clone(),
        _ => crate::theme::setting::Values::defaults(theme.settings()),
    }
}

/// The key a Restore Defaults is undone by, and its name.
pub const RESTORE: &str = "restore";
/// Whether Restore Defaults on `side` has anything to change in `preset`: a setting of a half
/// there that isn't at its theme's default.
pub fn restorable(preset: &LookPreset, side: Side) -> bool {
    let fresh = LookPreset::fresh();
    side.appearances().iter().any(|&a| {
        let look = preset.get(a);
        look.settings != default_settings(&fresh, a, look.theme)
    })
}

/// Every setting of the theme in each half of `side` back to its default, whatever the theme (the
/// theme itself stays), a change ⌘Z takes back as one step. Which rows are split stays as it was.
pub fn restore_defaults(s: &mut SettingsWindow, side: Side) {
    follow_focus(s);
    close_menu(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let Some(mut preset) = was.get(&target).cloned() else { return };
    let fresh = LookPreset::fresh();
    for &appearance in side.appearances() {
        let look = preset.get_mut(appearance);
        look.settings = default_settings(&fresh, appearance, look.theme);
    }
    keep_edited(s, &target, preset);
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        // The pickers show what they held.
        editor.picker = None;
    }
    edited(s, was, target, side, RESTORE, display::app::restore_defaults());
}

impl Editor {
    /// The field of the color setting `key` on `side`.
    pub fn color(&self, side: Side, key: &str) -> Option<&ColorField> {
        self.colors.iter().find(|f| f.side == side && f.key == key)
    }

    pub fn color_mut(&mut self, side: Side, key: &str) -> Option<&mut ColorField> {
        self.colors.iter_mut().find(|f| f.side == side && f.key == key)
    }

    /// A field for each color the sheet shows of `preset`, by its side: one still shown and being
    /// typed in keeps its text, any other shows the color it holds now; each still shown keeps its
    /// refusal.
    pub fn show_colors(&mut self, preset: &LookPreset) {
        let mut fields = Vec::new();
        for (side, setting, value) in theme_rows(preset, self).controls() {
            let Value::Color(_) = value else { continue };
            let hex = || shown_color(preset, side, setting.key).map(Rgb::hex).unwrap_or_default();
            // One being typed in keeps its text; any other shows what's stored now, which a color
            // that follows changes with its Tone or its base.
            let field = match self.colors.iter().position(|f| f.side == side && f.key == setting.key) {
                Some(i) if self.colors[i].text.focused => self.colors.swap_remove(i),
                Some(i) => ColorField { text: TextEdit::new(hex()), ..self.colors.swap_remove(i) },
                None => ColorField { side, key: setting.key, text: TextEdit::new(hex()) },
            };
            fields.push(field);
        }
        self.colors = fields;
    }
}

/// A theme setting with its value, in one half.
pub type Held = (&'static crate::theme::setting::Setting, Value);

/// What the editor sheet shows of a Look Preset, in two columns, ☀ Light and ☾ Dark.
pub enum ThemeRows {
    /// One theme in both halves: its Theme row joined (one pop-up) unless split by hand, and a
    /// row for each of its settings, each joined (one control for both) while its two values
    /// agree and it isn't split by hand, else split (one in each column).
    Same { theme_joined: bool, rows: Vec<ThemeRow> },
    /// A theme in each half: two lists that share no rows, each its half's Theme then its own
    /// theme's settings.
    Apart { light: Vec<Held>, dark: Vec<Held> },
}

/// A setting's row, with one theme in both halves.
pub struct ThemeRow {
    pub setting: &'static crate::theme::setting::Setting,
    pub light: Value,
    pub dark: Value,
    pub joined: bool,
}

impl ThemeRows {
    /// Every control it shows, by the side it sets: one for both of a joined row, one for each
    /// half of a split one, and each column's own.
    pub fn controls(&self) -> Vec<(Side, &'static crate::theme::setting::Setting, Value)> {
        let (light, dark) = (Side::Only(Appearance::Light), Side::Only(Appearance::Dark));
        match self {
            ThemeRows::Same { rows, .. } => rows
                .iter()
                .flat_map(|r| match r.joined {
                    true => vec![(Side::Both, r.setting, r.light)],
                    false => vec![(light, r.setting, r.light), (dark, r.setting, r.dark)],
                })
                .collect(),
            ThemeRows::Apart { light: l, dark: d } => {
                l.iter().map(|(s, v)| (light, *s, *v)).chain(d.iter().map(|(s, v)| (dark, *s, *v))).collect()
            }
        }
    }
}

/// Which of a setting's controls, on `sides`, takes the focus an undo of a change on `wanted`
/// gives: the one for both, if it's joined; else the one of that side, or, a change of both, the
/// first; none where only the other side has the setting.
pub fn focused_side(sides: &[Side], wanted: Side) -> Option<Side> {
    match (sides.contains(&Side::Both), wanted) {
        (true, _) => Some(Side::Both),
        (false, Side::Only(_)) => sides.contains(&wanted).then_some(wanted),
        (false, Side::Both) => sides.first().copied(),
    }
}

/// What the editor sheet shows of `preset` ([`ThemeRows`]).
pub fn theme_rows(preset: &LookPreset, editor: &Editor) -> ThemeRows {
    let (light, dark) = (&preset.light, &preset.dark);
    if light.theme.id() != dark.theme.id() {
        return ThemeRows::Apart { light: light.settings.iter().collect(), dark: dark.settings.iter().collect() };
    }
    // A color compares as it shows: two following their bases are apart if they come to two colors.
    let (lr, dr) = (light.resolved(), dark.resolved());
    let rows = light.settings.iter().zip(dark.settings.iter()).map(|((setting, l), (_, d))| ThemeRow {
        setting,
        light: l,
        dark: d,
        joined: l.shown(setting.key, &lr) == d.shown(setting.key, &dr) && !editor.split.contains(setting.key),
    });
    ThemeRows::Same { theme_joined: !editor.split.contains(THEME), rows: rows.collect() }
}

/// The App icon's Edit…: its sheet over Settings, unless it's open already.
pub fn edit_icons(s: &mut SettingsWindow) {
    follow_focus(s);
    if s.sheet.as_ref().is_some_and(|sheet| sheet.icons().is_none()) {
        open_over(s, |s| Over::Icons(IconSheet { opened: s.app_icon.choice.clone() }));
    }
}

/// `over` opens over Settings, made by `open` once the sheet open over it, if any, has ended as
/// closing it ends it ([`close_over`]): what it changes is its own for ⌘Z from now on, until it
/// closes. With Settings closed, nothing.
pub(crate) fn open_over(s: &mut SettingsWindow, open: impl FnOnce(&mut SettingsWindow) -> Over) {
    if s.sheet.is_none() {
        return;
    }
    close_over(s);
    let over = open(s);
    let session = over.session();
    s.sheets += 1;
    let id = s.sheets;
    if let Some(sheet) = &mut s.sheet {
        sheet.over = Some(over);
    }
    s.main.post(move |s, _| crate::changes::sheet_opened(s, session, id));
}

/// The number of the sheet open over the window, if one is.
fn open_sheet(s: &SettingsWindow) -> Option<u64> {
    s.sheet.as_ref().is_some_and(SettingsSheet::over).then_some(s.sheets)
}

/// A sheet over Settings ended, settled here already: the main window
/// drops its steps, and lists `into`, the one step a Done that changed something leaves.
pub(crate) fn sheet_closed(s: &SettingsWindow, into: Option<crate::changes::Was>) {
    s.main.post(move |s, _| crate::changes::sheet_closed(s, into));
}

/// Done in the App icon's sheet, Escape or ⌘W: it closes, keeping its picks as one step. At once,
/// and nothing later ([`crate::changes::session`]).
pub fn close_icons(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    sheet.refused.retain(|r| r.row != Row::Image);
    let Some(Over::Icons(IconSheet { opened })) = sheet.take_over(|over| matches!(over, Over::Icons(_))) else { return };
    // What the visit changed is one step of Undo, as the editor's Done is, said at once: what the
    // sheet showed as it ended, so a ⌘Z that hasn't taken its step by now takes none
    // ([`crate::changes::session`]). The icon the sheet opened on is what it is now
    // ([`poll_icons`] takes an image that's gone out of it).
    let opened = s.app_icon.opened_now(opened);
    let into = (s.app_icon.choice != opened).then(|| {
        let words = icon_change_words(&s.app_icon, opened.as_ref(), s.app_icon.choice.as_ref());
        crate::changes::Was::Icon(opened, words)
    });
    sheet_closed(s, into);
}

/// Each half of the App icon `choice`, `[dark, light]`: an icon's id, or `None` following the
/// theme.
pub fn halves(choice: Option<&Icons>) -> [Option<String>; 2] {
    let id = |id: &String| (id != FOLLOW).then(|| id.clone());
    match choice {
        None => [None, None],
        Some(Icons::One { icon }) => [id(icon), id(icon)],
        Some(Icons::Pair { dark, light }) => [id(dark), id(light)],
    }
}

/// The App icon choice with these halves, `[dark, light]`: both following the theme is no
/// choice, the same in both one icon.
pub fn choice_of(halves: [Option<String>; 2]) -> Option<Icons> {
    let id = |half: Option<String>| half.unwrap_or_else(|| FOLLOW.to_owned());
    match halves {
        [None, None] => None,
        [dark, light] if dark == light => Some(Icons::One { icon: id(dark) }),
        [dark, light] => Some(Icons::Pair { dark: id(dark), light: id(light) }),
    }
}

/// What a chip under an icon's tile (`id`; `None`, Follow theme's) chooses: ◐ (`half` `None`) it in
/// both halves, ☀ in Light and ☾ in Dark, the other half as it is.
pub fn chip_choice(icon: &AppIcon, id: Option<&str>, half: Option<Appearance>) -> Option<Icons> {
    let mut halves = halves(icon.choice.as_ref());
    let id = id.map(str::to_owned);
    match half {
        None => halves = [id.clone(), id],
        Some(Appearance::Dark) => halves[0] = id,
        Some(Appearance::Light) => halves[1] = id,
    }
    choice_of(halves)
}

/// Whether a chip under an icon's tile (`id`; `None`, Follow theme's) is in use: ◐ while both
/// halves are it, else ☀ while the Light half is and ☾ while the Dark half is.
pub fn chip_in_use(icon: &AppIcon, id: Option<&str>, half: Option<Appearance>) -> bool {
    let [dark, light] = halves(icon.choice.as_ref());
    let is = |h: &Option<String>| h.as_deref() == id;
    let both = is(&dark) && is(&light);
    match half {
        None => both,
        Some(Appearance::Light) => !both && is(&light),
        Some(Appearance::Dark) => !both && is(&dark),
    }
}

/// An icon's ◐, ☀ or ☾ chip (`id`; `None`, Follow theme's): the App icon [`chip_choice`] gives, a
/// change ⌘Z takes back.
pub fn choose_chip(s: &mut SettingsWindow, id: Option<&str>, half: Option<Appearance>) {
    let choice = chip_choice(&s.app_icon, id, half);
    choose_icon(s, choice);
}

/// A designed pair's tile: both its icons, a change ⌘Z takes back.
pub fn choose_pair(s: &mut SettingsWindow, i: usize) {
    let Some(pair) = s.app_icon.manifest.as_ref().and_then(|m| m.pairs().get(i)).cloned() else { return };
    choose_icon(s, Some(pair.icons()));
}

/// Whether the designed pair `i` is in use: both halves are its icons.
pub fn pair_in_use(icon: &AppIcon, i: usize) -> bool {
    let pair = icon.manifest.as_ref().and_then(|m| m.pairs().get(i));
    pair.is_some_and(|p| halves(icon.choice.as_ref()) == [Some(p.dark.clone()), Some(p.light.clone())])
}

/// "+ Add image…": a file dialog for an image, which becomes an icon of its own ([`add_image`]).
pub fn choose_image(s: &mut SettingsWindow, tx: &mut Tx) {
    follow_focus(s);
    let options = FileDialogOptions { title: display::settings::add_icon_image_title().into(), ..Default::default() }
        .filter("Images", &crate::ui::IMAGES);
    tx.open_file(options, move |s: &mut SettingsWindow, chosen, _| match chosen {
        Ok(Some(path)) => add_image(s, &path),
        Ok(None) => {}
        Err(e) => {
            if let Some(sheet) = &mut s.sheet {
                sheet.refuse(Row::Image, display::sentence(&display::settings::cant_ask_for_image(e)));
            }
        }
    });
}

/// The image file at `path` (chosen, or dropped on the sheet) becomes an icon of its own, a tile
/// after the others, kept; added already, nothing. One that can't be read: why, under the tiles.
pub fn add_image(s: &mut SettingsWindow, path: &Path) {
    follow_focus(s);
    let id = format!("{}{}", crate::platform::app_icon::FILE, path.display());
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| r.row != Row::Image);
    }
    s.app_icon.add(id);
    poll_icons(s);
}

/// What the loader has read of the image files, taken: a tile for each image just added, a line
/// under the tiles for each that can't be one; whether there was any.
pub fn poll_icons(s: &mut SettingsWindow) -> bool {
    let arrived = s.app_icon.poll();
    let any = !arrived.is_empty();
    for arrival in arrived {
        if let (Arrival::Refused(why), Some(sheet)) = (arrival, &mut s.sheet) {
            sheet.refuse(Row::Image, display::sentence(&why));
        }
    }
    any
}

/// An added image's ×: its tile goes. A half showing it follows the theme from then, never the
/// other half's icon: a change ⌘Z takes back (the tile stays gone).
pub fn remove_image(s: &mut SettingsWindow, id: &str) {
    follow_focus(s);
    s.app_icon.forget(id);
    let icon = &mut s.app_icon;
    (icon.show)(IconChange::Added(&icon.added));
    let choice = choice_of(halves(s.app_icon.choice.as_ref()).map(|half| half.filter(|h| h != id)));
    if choice != s.app_icon.choice {
        choose_icon(s, choice);
    }
}

/// Return in a field: `setting` sent, unless it's what's stored and no change of its setting is on
/// its way, when the field only shows it again: nothing changes, so there's no step for ⌘Z to take.
fn send_field(s: &mut SettingsWindow, setting: Setting) {
    let Some(sheet) = &mut s.sheet else { return };
    let stored = sheet.service.clone().filter(|stored| holds(stored, &setting));
    match stored {
        Some(stored) if !sheet.waiting.iter().any(|w| w.name() == setting.name()) => sheet.answered(Row::Service(setting.name()), stored),
        Some(_) | None => ask(s, setting),
    }
}

/// Whether `settings` already hold what a field's `setting` sets.
fn holds(settings: &Settings, setting: &Setting) -> bool {
    match setting {
        Setting::ListenPort(Some(port)) => settings.listen_port == proto::ListenPort::Pinned(*port),
        Setting::SpeedLimit { direction, bytes_per_sec } => settings.speed_limits.get(*direction).map(u64::from) == *bytes_per_sec,
        Setting::StopSeeding { at: SeedingLimit::Ratio, value } => settings.seeding.ratio.map(|r| r.hundredths()) == *value,
        Setting::StopSeeding { at: SeedingLimit::Time, value } => settings.seeding.time.map(|t| t.minutes()) == *value,
        Setting::ListenPort(None) | Setting::DefaultDestination(_) | Setting::Upnp(_) | Setting::KeepAwake(_) => false,
    }
}

/// Sends `setting`, its control showing it as asked until it's answered: a change to undo, if it
/// changes anything.
fn ask(s: &mut SettingsWindow, setting: Setting) {
    // A field this change took the focus from is applied first: the order a person made them in.
    follow_focus(s);
    if let Some(sheet) = &mut s.sheet {
        sheet.waiting.push(setting.clone());
    }
    s.main.post(move |s, _| send(s, setting, |_| {}));
}

/// Sends `setting` from the main window: Settings shows its answer at its row if it's open, and
/// `told` runs once it's made a change. The palette's (#434) and Settings' own.
pub fn send(s: &mut Phantom, setting: Setting, told: impl FnOnce(&mut Phantom) + Send + 'static) {
    let by = crate::changes::sent(s, setting.name());
    let done = answer(Row::Service(setting.name()));
    s.service.set_setting(
        setting,
        Some(by),
        Box::new(move |s: &mut Phantom, result: Result<proto::SettingSet, Failure>, tx: &mut Tx| {
            crate::changes::answered(s, by, result.as_ref().ok());
            if let Ok(set) = &result {
                s.service_settings = Some(set.settings.clone());
                if set.change.is_some() {
                    told(s);
                }
            }
            done(s, result.map(|set| set.settings), tx);
        }),
    );
}

/// The setting a row of the sheet changes, by its key in the settings file; none for a row that
/// isn't one setting's (reading them all, a Look Preset's field).
fn row_setting(row: Row) -> Option<&'static str> {
    match row {
        Row::Service(name) => Some(name.key()),
        Row::All | Row::Color(..) | Row::PresetName | Row::Image => None,
    }
}

/// The answer to a change of `row`, or to opening: shown while the sheet's open. A refusal shows
/// under its row; a failure (the torrents didn't start again with a new port, say) also goes to
/// the status bar as an error, which outlives the sheet.
fn answer(row: Row) -> Done<Result<Settings, Failure>> {
    Box::new(move |s: &mut Phantom, result, _| {
        if let Err(failure @ (Failure::Failed(_) | Failure::Lost(_) | Failure::Stuck { .. } | Failure::Error(_))) = &result {
            let of = row_setting(row).map(|key| display::settings::setting_short(key).to_owned()).unwrap_or_default();
            let why = display::sentence(&format!("{failure:#}"));
            let open = row_setting(row).map(crate::model::retry::open_settings);
            let notice = Notice::error(display::settings::setting_not_changed()).with_listing(display::notice::Listing::new(&of, &why));
            s.bar.tell(notice.with_actions(open.into_iter().collect()));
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

/// Where the folder picker starts without a default destination: `~/Downloads`.
fn downloads() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| Path::new(&home).join("Downloads"))
}
