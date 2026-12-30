//! The Settings window's side of the command palette (#434): ⌘P there lists the entries that apply
//! in Settings, from the same registry as the main window's (`model::palette`), and what it does is
//! done in place. This is only what differs from the main window ([`Host`]): the context, the sheet's
//! and the page's buttons, and acting directly on the window instead of asking it. The app's commands
//! are the main window's: it has what they act on ([`run_in_app`], [`AppFacts`]).
//!
//! | Entry | Main window | Settings |
//! |---|---|---|
//! | A setting's jump (⌘Return) | opens Settings, the control focused | focuses the control where it is |
//! | A place, a tab | opens Settings there | goes there |
//! | An on/off setting (Return) | flips it, the status bar telling so with Undo | flips it: the control shows it, ⌘Z takes it back |
//! | Sort by…, Torrent list columns… | the palette's second step, the menu | the same, in the main window |
//! | A button of the sheet or the page | none | does what it does |
//!
//! With a sheet open the palette lists its buttons and the app's commands that leave it as it is.
//! What would replace it isn't listed, in either window ([`Scope`](crate::commands::Scope)).

use proto::Settings;
use rune::Tx;

use super::{Over, SettingsWindow, Side, Switch, Tab};
use crate::changes::{Target, Themes};
use crate::commands::{Command, Context, CustomizeSheet, Focus, InApp, Offer, OnSheet, Sheet, ThemeSheet};
use crate::model::palette::{self, AppFacts, Entry, Group, Host, Palette, Place, SettingRef, app_commands, command_entry};
use crate::style::saved::{Name, SavedTheme};
use crate::style::theme::{Appearance, Theme};
use crate::windows::Which;

impl SettingsWindow {
    /// What's open over the window.
    pub(crate) fn over(&self) -> Sheet {
        match self.sheet.as_ref().and_then(|sheet| sheet.over.as_ref()) {
            Some(Over::Customize(_)) => Sheet::Customize,
            Some(Over::Icons(_)) => Sheet::AppIcon,
            Some(Over::Theme(_)) => Sheet::Theme,
            None => Sheet::Closed,
        }
    }

    /// The Theme sheet's theme, while it's open: what its commands' `when` reads.
    fn theme_sheet(&self) -> Option<ThemeSheet> {
        self.sheet_theme().map(|(_, theme)| ThemeSheet { theme })
    }

    /// What Restore Defaults reads of Customize, while it's open.
    fn customize_sheet(&self) -> Option<CustomizeSheet> {
        self.sheet.as_ref()?.customize()?;
        Some(CustomizeSheet {
            restorable: Appearance::BOTH.map(|a| super::customize::restorable(self, Side::Only(a))),
            apart: !super::customize::joinable(self),
        })
    }

    /// The theme the Theme sheet edits, while it's open, with what it edits.
    fn sheet_theme(&self) -> Option<(Target, Theme)> {
        let target = self.sheet.as_ref()?.target()?.clone();
        let theme = Themes::of(&self.looks.borrow(), &self.saved).get(&target)?.clone();
        Some((target, theme))
    }
}

/// Does the app's command `c` from Settings, by its key or from the palette: the main window has what
/// it acts on, and comes to the front for what's seen or answered there.
pub fn run_in_app(s: &SettingsWindow, c: InApp) {
    s.main.post(move |m, tx| {
        if matches!(c, InApp::AddFile | InApp::SortBy | InApp::Columns) {
            m.window.raise();
        }
        crate::commands::run_in_app(m, c, tx);
    });
}
/// Show in Settings: the control of `of` focused, in place.
pub fn show_setting_ref(s: &mut SettingsWindow, of: SettingRef, tx: &mut Tx) {
    match of {
        SettingRef::Service(key) => super::show_service(s, key, tx),
        SettingRef::Themes => super::show_themes(s, tx),
        SettingRef::MoveTo(_) | SettingRef::SortBy => {}
    }
}

impl Host for SettingsWindow {
    fn palette(&self) -> &Palette {
        &self.palette
    }

    fn palette_mut(&mut self) -> &mut Palette {
        &mut self.palette
    }

    fn shown(&self) -> bool {
        self.sheet.is_some()
    }

    fn context(&self) -> Context<'_> {
        let sheet = self.sheet.as_ref();
        Context {
            tab: sheet.map_or(Tab::default(), |sheet| sheet.tab),
            sheet: self.over(),
            look: self.theme_sheet(),
            customize: self.customize_sheet(),
            can_save_as: sheet.is_some_and(|sheet| sheet.save_as.is_none()),
            can_edit_icon: super::customize::customizable(&self.app_icon).is_some(),
            undo: self.palette.app.undo.is_some(),
            notices: self.palette.app.notices,
            zoom: self.zoom.borrow().get(),
            ..Context::empty(Which::Settings, Focus::List)
        }
    }

    /// The buttons of the open sheet, or with none of the tab shown, then the app's commands.
    fn commands(&self) -> Vec<Entry> {
        let ctx = self.context();
        let group = if ctx.sheet == Sheet::Closed { Group::Here } else { Group::Sheet };
        let buttons = OnSheet::ALL.into_iter().map(Command::Sheet).filter(|c| c.offer(&ctx) == Offer::Enabled);
        let mut entries: Vec<Entry> = buttons.map(|c| command_entry(c, group, c.spec().name.to_owned())).collect();
        entries.extend(app_commands(&ctx, |c| match (c, &self.palette.app.undo) {
            (InApp::Undo, Some(undo)) => undo.clone(),
            _ => c.spec().name.to_owned(),
        }));
        entries
    }

    fn service_settings(&self) -> Option<&Settings> {
        self.sheet.as_ref().and_then(|sheet| sheet.service.as_ref())
    }

    fn saved_themes(&self) -> Vec<SavedTheme> {
        self.saved.list().to_vec()
    }

    /// The theme the sheet edits, else the current theme.
    fn editing(&self) -> (Target, Theme) {
        self.sheet_theme().unwrap_or_else(|| (Target::Active, self.looks.borrow().theme().clone()))
    }

    fn heading_of(&self, group: Group) -> String {
        match (group, self.sheet.as_ref()) {
            (Group::Sheet, Some(sheet)) if sheet.customize().is_some() || sheet.icons().is_some() => "App icon".to_owned(),
            (Group::Sheet, Some(sheet)) => match sheet.target() {
                Some(Target::Saved(name)) => name.as_str().to_owned(),
                Some(Target::Active) | None => client::display::settings::current_theme().to_owned(),
            },
            (Group::Here, Some(sheet)) => sheet.tab.label().to_owned(),
            _ => String::new(),
        }
    }

    /// Both windows show it; with nothing to preview, the saved theme the sheet is open on (which
    /// it previews while it's open), else the current theme.
    fn show_preview(&self, shown: Option<&Theme>) {
        let baseline = match self.sheet.as_ref().and_then(|sheet| sheet.target()) {
            Some(Target::Saved(name)) => self.saved.get(name).map(|p| p.theme.clone()),
            Some(Target::Active) | None => None,
        };
        let want = shown.cloned().or(baseline);
        if self.looks.borrow().previewed() != want.as_ref() {
            self.looks.borrow_mut().preview(want.as_ref());
            // The main window draws it once it runs what's posted.
            self.main.post(|_, _| {});
        }
    }

    /// One palette at a time: it previews in both windows.
    fn opening(&mut self) {
        self.main.post(|m, _| {
            if m.palette.is_open() {
                crate::model::palette::close(m);
            }
        });
    }

    /// Asks the main window what its Undo would take back, and whether it has a notice.
    fn opened(&mut self) {
        self.main.post(|m, _| {
            let undo = crate::changes::can_undo(m).then(|| crate::changes::menu_title(m));
            let facts = AppFacts { undo, notices: !m.bar.entries().is_empty() };
            m.settings.post(|w, _| w.palette.app = facts);
        });
    }

    fn run_command(&mut self, command: Command, _: Option<proto::TorrentId>, _: Option<proto::AbsolutePath>, tx: &mut Tx) {
        match command {
            Command::Sheet(c) => (c.decl().run)(self, c, tx),
            Command::App(c) => run_in_app(self, c),
            Command::Torrents(_) | Command::Files(_) => unreachable!("Settings has no list"),
        }
    }

    /// The columns are the main window's: Sort by… opens there.
    fn choose_step(&mut self, of: SettingRef, name: String, tx: &mut Tx) {
        if of == SettingRef::SortBy {
            palette::dismiss(self, tx);
            run_in_app(self, InApp::SortBy);
        } else {
            palette::choose_step(self, of, name, tx);
        }
    }

    fn edit_saved(&mut self, name: Name) {
        super::show_tab(self, Tab::Appearance);
        super::themes::edit_named(self, &name);
    }

    fn open_place(&mut self, place: Place, tx: &mut Tx) {
        match place {
            Place::Settings => {}
            Place::Tab(tab) => super::show_tab(self, tab),
            Place::EditTheme => {
                super::show_tab(self, Tab::Appearance);
                super::themes::edit_active(self);
            }
            Place::AppIcon => super::show_icons(self, tx),
        }
    }

    fn show(&mut self, of: SettingRef, tx: &mut Tx) {
        show_setting_ref(self, of, tx);
    }

    fn flip_switch(&mut self, switch: Switch, _: &str) {
        super::toggle(self, switch);
    }

    fn apply_theme(&mut self, name: Name, half: Option<Appearance>) {
        super::themes::apply_named(self, &name, half);
    }

    /// Settings has no status bar: the control that changed shows it, and ⌘Z takes it back.
    fn tell(&mut self, _: String, _: &str) {}

    fn undo(&mut self) {
        self.main.post(|m, _| crate::changes::press(m));
    }
}
