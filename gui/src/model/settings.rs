//! The Settings window (#257) and what its controls do: [`SettingsWindow`], its own state, with the
//! sheet while it's open. It reaches the service and the undo list through the main window, which
//! owns them ([`crate::windows`]). The service's settings (default destination,
//! keeping the Mac awake, listening port, UPnP, speed limits) are asked for when it opens and changed one at a time, each applied at
//! once: the service answers with all of them as they now are, which the sheet then shows. They
//! stream too, so another client's change shows at once ([`SettingsSheet::observe`]). The App
//! icon is the GUI's own, in [`AppIcon`], and so is the look, the current theme in
//! [`Looks`](crate::style::theme::Looks), whose style settings the editor sheet sets ([`set_style`]).
//! A value that can't be used is refused with why, under its row, and nothing changes. Each change
//! that takes effect is one step of Undo ([`crate::changes`], #221, #255).
//!
//! A text setting (port, speed limits, seeding limits, style colors; one path, [`Row`]) is applied by Return, or when its field
//! loses focus ([`follow_focus`], and by hand on closing the sheet or the window losing the front,
//! [`left_window`]) (#254): a value
//! that can't be used isn't kept then, the stored one comes back with the reason under the row.
//! Escape in a field being edited ([`escape`]) puts the stored value back and nothing else.

mod app_icon;
pub mod customize;
mod editor;
pub mod palette;
mod service;
pub mod size;
#[cfg(test)]
mod tests;
pub mod themes;

use client::display;
use proto::{Direction, SeedingLimit, Setting, SettingName, Settings};
use rune::{FileDialogOptions, TextEdit, Tx};

pub use app_icon::*;
pub use editor::*;
pub use service::*;

use super::Phantom;
use crate::changes::{Target, Themes};
use crate::listed::listed_enum;
use crate::notice::{Notice, NoticeAction};
use crate::style::oklab::{Gamut, Okhsl};
use crate::style::saved::{Name, Saved};
use crate::style::setting::{Rgb, Space, Value};
use crate::style::theme::Appearance;
use crate::style::theme::Looks;
use crate::windows::{Inbox, Link, Shared, Window};
/// The Settings window's state: the sheet while it's open, the App icon, and the way to the main
/// window, which has the service and the undo list.
pub struct SettingsWindow {
    /// While the window is open.
    pub sheet: Option<SettingsSheet>,
    pub app_icon: AppIcon,
    /// The current theme, and the look each Appearance shows: the main window's too.
    pub looks: Shared<Looks>,
    /// The zoom of both windows ([`super::zoom`]), and the one this window last showed.
    pub zoom: Shared<super::zoom::Zooms>,
    pub zoomed: super::zoom::Applied,
    /// The saved themes, which only Settings shows.
    pub saved: Saved,
    /// Why the default destination can't be reached, as the main window's latest snapshot says
    /// (#209): the folder's row shows it as it changes.
    pub default_unavailable: Option<proto::Unavailable>,
    /// Why peers on the internet likely can't connect, as the main window's latest snapshot says
    /// (#9): Network's page says why and what to do.
    pub reach: Option<proto::HardToReach>,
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
    /// The gamut of the screen the window is on, which the color picker is measured against: P3 on
    /// a wide-color screen, sRGB on another ([`to_screen`]).
    pub screen: Gamut,
    /// What the window's blocks keep between frames ([`crate::ui::Ui::local`]).
    pub locals: crate::ui::Locals,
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
            zoom: Shared::default(),
            zoomed: Default::default(),
            saved,
            default_unavailable: None,
            reach: None,
            main,
            inbox,
            palette: Default::default(),
            window,
            told: Told::default(),
            size: Default::default(),
            sheets: 0,
            screen: Gamut::default(),
            locals: Default::default(),
        }
    }

    /// The zoom shared with the main window.
    pub fn with_zoom(self, zoom: Shared<super::zoom::Zooms>) -> Self {
        Self { zoom, ..self }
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
    /// The chip an undo of an Apply focuses, with `focus` naming the saved themes.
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
    /// the style under it, and the window still had it focused): nowhere.
    gone: TextEdit,
}

/// The sheet over Settings: at most one is open, and opening one ends the one open first
/// ([`open_over`]). Each is an undo session of its own ([`crate::changes::session`]). Save as… is
/// no sheet: it's a line on the Appearance tab, which one can cover.
pub enum Over {
    /// A theme being edited.
    Theme(EditSheet),
    /// The App icon's: a row for every icon, each with its chips.
    Icons(IconSheet),
    /// The App icon's Customize.
    Customize(customize::Customize),
}

impl Over {
    /// Its undo session.
    fn session(&self) -> crate::changes::session::Sheet {
        use crate::changes::session::Sheet;
        match self {
            Over::Theme(_) => Sheet::Editor,
            Over::Icons(_) => Sheet::Icons,
            Over::Customize(_) => Sheet::Customize,
        }
    }
}

/// A chip of a saved theme's row: ◐ (`half` is `None`), ☀ or ☾.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: Name,
    pub half: Option<Appearance>,
}

/// Save as…: the name typed, and, for a name a saved theme has, the question whether to replace
/// it.
pub struct SaveAs {
    pub name: TextEdit,
    pub replace: Option<Name>,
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
        /// The themes (the current theme and the saved ones, whose editor sheet sets a style in each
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

/// The tab a setting is on; a name of something in one (`theme.light.tone`), its tab.
pub fn tab_of(setting: &str) -> Option<Tab> {
    let setting = setting_of(setting);
    match service_setting(setting) {
        Some(service) => Some(service.tab),
        None => (APPEARANCE.contains(&setting) || matches!(setting, "app_icon_settings" | "zoom")).then_some(Tab::Appearance),
    }
}

/// The setting a reset name is in: `theme` for `theme.light.tone`.
fn setting_of(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// What a refusal is about: the row it shows under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Row {
    /// Reading the settings: under the sheet's title.
    All,
    /// A service setting's row.
    Service(SettingName),
    /// A color style setting's field, in the sheet's editor, on a side.
    Color(Side, &'static str),
    /// The name to save the active theme as.
    ThemeName,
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
    #[cfg(feature = "headless")]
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
            Row::ThemeName => self.save_as.as_ref().map(|a| &a.name),
            Row::All | Row::Image => None,
        }
    }

    fn field_mut(&mut self, row: Row) -> Option<&mut TextEdit> {
        match row {
            Row::Service(name) => self.text_mut(name),
            Row::Color(side, key) => self.editor_mut()?.color_mut(side, key).map(|f| &mut f.text),
            Row::ThemeName => self.save_as.as_mut().map(|a| &mut a.name),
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

    /// Whether a sheet is open over the window: a theme's, the App icon's, or its Customize.
    pub fn over(&self) -> bool {
        self.over.is_some()
    }

    /// The theme's sheet, while it's the one open.
    pub fn edit(&self) -> Option<&EditSheet> {
        match &self.over {
            Some(Over::Theme(edit)) => Some(edit),
            Some(Over::Icons(_) | Over::Customize(_)) | None => None,
        }
    }

    pub fn edit_mut(&mut self) -> Option<&mut EditSheet> {
        match &mut self.over {
            Some(Over::Theme(edit)) => Some(edit),
            Some(Over::Icons(_) | Over::Customize(_)) | None => None,
        }
    }

    /// The App icon's sheet, while it's the one open.
    pub fn icons(&self) -> Option<&IconSheet> {
        match &self.over {
            Some(Over::Icons(icons)) => Some(icons),
            Some(Over::Theme(_) | Over::Customize(_)) | None => None,
        }
    }

    /// The App icon's Customize sheet, while it's the one open.
    pub fn customize(&self) -> Option<&customize::Customize> {
        match &self.over {
            Some(Over::Customize(customize)) => Some(customize),
            Some(Over::Theme(_) | Over::Icons(_)) | None => None,
        }
    }

    pub fn customize_mut(&mut self) -> Option<&mut customize::Customize> {
        match &mut self.over {
            Some(Over::Customize(customize)) => Some(customize),
            Some(Over::Theme(_) | Over::Icons(_)) | None => None,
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

    /// The space the hex field of a color row is in: its picker's, while it's open, else the
    /// color's own.
    fn hex_space(&self, row: Row, rgb: Rgb) -> Space {
        let Row::Color(side, key) = row else { return Space::Srgb };
        self.editor().and_then(|e| e.picker.as_ref()).filter(|p| p.side == side && p.key == key).map_or(rgb.space(), |p| p.space)
    }

    /// What a row's field shows for what's stored; `None` for a row without a field, or before
    /// the service has answered.
    fn stored_text(&self, row: Row, looks: &Looks, saved: &Saved) -> Option<String> {
        if let Row::Color(side, key) = row {
            let themes = Themes::of(looks, saved);
            return shown_color(themes.get(self.target()?)?, side, key)
                .map(|rgb| rgb.hex_kept(self.field(row).map_or("", |f| f.text.as_str()), self.hex_space(row, rgb)));
        }
        let settings = self.service.as_ref()?;
        match row {
            Row::Service(name) => service(name).field().map(|field| (field.text)(settings)),
            Row::All | Row::Color(..) | Row::ThemeName | Row::Image => None,
        }
    }

    /// The text field being edited: focused, with text other than what it shows of what's stored;
    /// the theme's name, with any.
    fn edited(&self, looks: &Looks, saved: &Saved) -> Option<Row> {
        let name = self.save_as.as_ref().filter(|a| a.name.focused && !a.name.text.is_empty()).map(|_| Row::ThemeName);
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

    fn seeding_mut(&mut self, at: SeedingLimit) -> &mut TextEdit {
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

    fn limit_mut(&mut self, direction: Direction) -> &mut TextEdit {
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
    fn answered_undo(&mut self, name: SettingName, settings: Settings) {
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

/// The saved themes' section, on Appearance.
pub fn show_themes(s: &mut SettingsWindow, tx: &mut Tx) {
    show(s, themes::SETTING, None, Some(tx));
}

/// The App icon's Choose…: Settings at Appearance with the sheet of every icon open, the tile of
/// the icon in use focused.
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
    choose_icons(s);
    focus_icon_in_use(s, tx);
}

/// [`show_setting`], with `chip` the one of the saved themes that takes the focus, if the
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
/// focuses once nothing has the focus; `chip`, the saved themes' one that takes it. With the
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

/// What reading `file` (`gui.json`, or the service's `settings.json`, both in the data dir) reset,
/// if anything: a warning that explains, with Reveal in Finder for the copy of the file as it was,
/// and Open settings ([`open_reset`]) (#72).
pub fn reset_notice(reset: &[String], file: &str) -> Option<Notice> {
    // A style setting is worded here, by its style; the rest by `display`.
    // The status bar's line holds no name the user chose (a saved theme's): those are the list's.
    let lines: Vec<String> = reset.iter().map(|name| crate::style::theme::reset_line(name).unwrap_or_else(|| name.clone())).collect();
    if lines.is_empty() {
        return None;
    }
    // The list names every setting reset, as Settings labels it, a saved theme by its name.
    let names: Vec<String> = reset
        .iter()
        .zip(&lines)
        .map(|(name, line)| crate::style::theme::reset_label(name).unwrap_or_else(|| display::settings::setting_label(line).to_owned()))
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
    s.main.post(|s, _| {
        s.tell_reach();
        s.service.settings(answer(Row::All, None));
    });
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
/// icon's sheet, another theme): a theme's and the Customize sheet drop their changes, as
/// Cancel does (only Done keeps them); the App icon's keeps its picks, as they're made.
pub fn close_over(s: &mut SettingsWindow) {
    match s.sheet.as_ref().and_then(|sheet| sheet.over.as_ref()) {
        Some(Over::Theme(_)) => themes::cancel(s),
        Some(Over::Icons(_)) => close_icons(s),
        Some(Over::Customize(_)) => customize::cancel(s),
        None => {}
    }
}

/// Done in the sheet over the window, whichever it is.
pub fn done_over(s: &mut SettingsWindow) {
    match s.sheet.as_ref().and_then(|sheet| sheet.over.as_ref()) {
        Some(Over::Theme(_)) => themes::close(s),
        Some(Over::Icons(_)) => close_icons(s),
        Some(Over::Customize(_)) => customize::done(s),
        None => {}
    }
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
    // A theme's sheet and the Customize sheet drop what was done in them, as Cancel does;
    // the App icon's sheet keeps its picks.
    close_over(s);
    leave_all(s);
    s.sheet = None;
    tell(s);
    // A saved theme's sheet goes with it, and so does its preview.
    themes::preview(s);
}

/// The window lost the front, to the main window or another app: that leaves the field being edited,
/// which applies it (#254), so whatever the other window does next comes after it.
pub fn left_window(s: &mut SettingsWindow) {
    leave_all(s);
}

/// Called before every frame: the open color picker's swatch is kept in sight. A note that comes or goes under
/// its row, whatever brought it or took it away, moves the row's swatch, which the picker opens beside, so
/// the sheet scrolls to show it again (#539).
pub fn keep_picker_in_sight(s: &mut SettingsWindow, tx: &mut Tx) {
    let Some(sheet) = &mut s.sheet else { return };
    let Some((side, key)) = sheet.editor().and_then(|e| e.picker.as_ref()).map(|p| (p.side, p.key)) else { return };
    let note = sheet.refused(Row::Color(side, key)).map(str::to_owned);
    let Some(picker) = sheet.editor_mut().and_then(|e| e.picker.as_mut()) else { return };
    if picker.note != note {
        picker.note = note;
        tx.scroll_into_view(format!("edit-{key}-{}-swatch", side.key()));
    }
}

/// What Settings tells the main window of itself, for its menus (#789): one value, posted whole
/// when it changes ([`tell`]), so no fact is told on one side and forgotten on the other.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Told {
    /// Settings shows: the Window menu lists it.
    pub shown: bool,
    /// A field of Settings has the focus: Edit is the field's own there.
    pub field: bool,
    /// What's open over Settings: the main window's palette offers nothing that would replace it.
    pub sheet: crate::commands::Sheet,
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
            sheet: s.over(),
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
        Row::Color(..) => Rgb::parse(text, sheet.hex_space(row, Rgb::Srgb([0; 3])))
            .map(Change::Color)
            .ok_or_else(|| display::settings::not_a_color().to_owned()),
        Row::All | Row::ThemeName | Row::Image => return None,
    })
}

/// Makes the change: sent to the service, or set in the style.
fn apply(s: &mut SettingsWindow, row: Row, change: Change) {
    match (change, row) {
        (Change::Send(setting), _) => send_field(s, setting),
        (Change::Color(rgb), Row::Color(..)) => {
            let typed = s.sheet.as_ref().and_then(|sheet| sheet.field(row)).map(|f| f.text.clone()).unwrap_or_default();
            apply_color(s, row, rgb, &typed);
        }
        (Change::Color(_), _) => {}
    }
}

/// `rgb`, read from the hex `typed`, set by hand on a color row: the field keeps the text typed
/// (trimmed, lower case), and the picker's markers go where it sits.
pub(super) fn apply_color(s: &mut SettingsWindow, row: Row, rgb: Rgb, typed: &str) {
    let Row::Color(side, key) = row else { return };
    let screen = s.screen;
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| r.row != row);
        if let Some(editor) = sheet.editor_mut() {
            if let Some(field) = editor.color_mut(side, key) {
                field.text = TextEdit::new(typed.trim().to_ascii_lowercase());
            }
            if let Some(picker) = editor.picker.as_mut().filter(|p| p.side == side && p.key == key) {
                picker.at = Okhsl::of_rgb(screen, rgb);
            }
        }
    }
    set_style(s, side, key, Value::Color(Some(rgb)));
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

#[cfg(feature = "headless")]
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
/// keeps the focus; else the theme's sheet closes; else Save as…, on its tab, is cancelled (its
/// question first, back to the name). Whether it did one; else Escape closes the window.
pub fn escape(s: &mut SettingsWindow) -> bool {
    let Some(sheet) = &mut s.sheet else { return false };
    if let Some(row) = sheet.edited(&s.looks.borrow(), &s.saved) {
        // Save as…'s name has nothing stored: it's cancelled.
        if row == Row::ThemeName {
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
    // A theme's sheet is cancelled; the App icon's closes.
    let close: Option<fn(&mut SettingsWindow)> = sheet.over.as_ref().map(|over| match over {
        Over::Theme(_) => themes::cancel,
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
            sheet.refused.retain(|r| r.row != Row::ThemeName);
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
    let directory = current.map(|folder| folder.into_path_buf()).or_else(proto::platform::downloads);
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

/// An app setting changed, from `was`: a change ⌘Z takes back, on the main window's list.
pub(crate) fn app_changed(s: &SettingsWindow, was: crate::changes::Was) {
    s.main.post(move |s, _| crate::changes::app_changed(s, was));
}

/// ⌘Z undid an app setting, which was `was`: it's back, shown here at its control, opened if
/// Settings was closed, and the status bar tells what it went back to. A style setting shows in
/// the sheet of the theme it's of, opened if it was closed.
///
/// `sheet` is the number of the sheet it was a step of, if it was one's. A step of a sheet
/// (a theme's editor, Customize, the App icon's) whose sheet has ended since the ⌘Z was pressed is dropped: the sheet
/// settled everything as it ended ([`crate::changes::session`]), and what was done here since is
/// not this step's to change.
pub fn undo_app(s: &mut SettingsWindow, was: crate::changes::Was, sheet: Option<u64>, tx: &mut Tx) {
    use crate::changes::Was;
    let ended = sheet.is_some_and(|id| open_sheet(s) != Some(id));
    if ended && matches!(was, Was::Style { .. } | Was::Tints(_) | Was::Icon(..)) {
        return;
    }
    let told = match was {
        Was::Icon(choice, _) => {
            // The App icon's sheet, open, shows the pick it went back to and stays open: ⌘Z in it
            // is its own, as in a theme's editor. Any other sheet ends first, as going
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
        Was::Style { key, label, was, target, side } => {
            let value = |themes: &Themes| themes.get(&target).map(|p| style_value(p, side, key)).unwrap_or_default();
            let undone = value(&Themes::of(&s.looks.borrow(), &s.saved));
            let back = value(&was);
            restore(s, was);
            // A saved theme's name is the user's: the list's, not the line's.
            let (named, of) = match &target {
                Target::Active => (style_named(label, side), None),
                Target::Saved(name) => (display::settings::of_a_saved_theme(&style_named(label, side)), Some(name.as_str().to_owned())),
            };
            themes::show_setting(s, target, key, side, tx);
            // A restore changed many settings: nothing one value tells.
            let told = match key {
                RESTORE => Notice::new(display::settings::setting_undone_short(&named)).brief(),
                _ => Notice::setting_undone(&named, &undone, &back),
            };
            match of {
                Some(theme) => {
                    Notice { more: told.more.map(|list| list.then(vec![crate::notice::Line::Muted(format!("In {theme}").into())])), ..told }
                }
                None => told,
            }
        }
        // It shows at the themes: the sheet open by then (a ⌘Z pressed just before it opened
        // comes back after) ends first, as going elsewhere ends it, so what it puts back isn't
        // put over the undo.
        Was::Themes(was, change) => {
            close_over(s);
            restore(s, was);
            themes::show_change(s, &change, tx);
            Notice::new(display::settings::theme_undone()).brief().with_names(change.words())
        }
        // An editor's Done: the themes as it opened on them, shown at the themes.
        Was::Edit(was, target) => {
            close_over(s);
            restore(s, was);
            show_setting(s, themes::SETTING, Some(tx));
            // A saved theme's name is the user's: the list's, not the line's.
            match &target {
                Target::Active => Notice::new(display::settings::setting_undone_short(&crate::changes::edit_words(&target))).brief(),
                Target::Saved(name) => Notice::new(display::settings::setting_undone_short(&display::settings::of_a_saved_theme("Edit")))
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

/// The current theme and the saved ones back to `was`, as an undo does: each look it changes
/// rebuilt and kept, the App icon the looks give shown, and the fields showing the values they went
/// back to, whatever was typed in them. A saved theme's sheet whose theme is gone closes.
pub fn restore(s: &mut SettingsWindow, was: Themes) {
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
        // A saved theme that's gone has its sheet closed.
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
