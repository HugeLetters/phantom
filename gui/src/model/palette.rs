//! The command palette (#33, #434): ⌘P opens a panel over the window listing the **entries** that
//! can be picked now, in the main window and in Settings alike. There is one registry
//! ([`registry`]): every entry says where it can appear and whether it's listed at once ([`Scope`]),
//! a command also when it can be done there (its `when`, in `commands`), and [`entries`] lists those
//! Enabled in the [`Context`] it's opened in. ⌘P always opens. A window gives the
//! palette only a [`Host`]: its context, its commands, how acting is done there. An entry is one of
//! three kinds ([`Kind`]):
//!
//! - an *action*, from the command list (`commands`): the commands for the selected torrents, those
//!   for the selected files (while the details pane's Files list shows some selected), then the
//!   app's (Add file…, and Undo, named after what it takes back, while there's something to);
//! - a *setting*, an on or off service setting (the table `model::settings::SERVICE`, which the
//!   Settings screen draws from too), with its value on the right and where it lives muted after its
//!   name; Themes, and Sort by…;
//! - a *place*: Settings, one of its tabs, the editor sheet of the current theme or of a saved one, the
//!   App icon's sheet of every icon (App icon…).
//!
//! Themes and Sort by… list their options in the palette: the
//! saved **themes** (each as ◐ for both halves, ☀ or ☾). The theme highlighted by
//! an arrow or by typing, or the one under the pointer, is *previewed* in both windows (`Looks::preview`, nothing
//! kept) once it was so for [`PREVIEW_AFTER`]; Return keeps it as one undo step, Escape or leaving the list puts the
//! look back, both at once.
//!
//! An entry may have **trigger words** ([`Entry::triggers`]): it's listed once one of them is typed, so
//! with nothing typed never, but for Recent ([`matched`]). Each torrent of the main window but the one
//! selected alone is a group of its own that way, with every command that can be done to it now, its name
//! the trigger of each ([`Group::Of`]). These groups come after all the others, the best match
//! first, then in the list's order. A command there acts on that torrent and leaves the list's selection
//! alone.
//!
//! Each group is under a muted heading naming what it acts on ([`heading`]); the headings aren't
//! rows: ↑ and ↓ and Return only know the entries. Its field has the focus; typing filters: each
//! word must match the entry's name, its keywords or its section ([`matching`]), best matches first, ↑ and ↓ move (round the ends). Escape goes
//! back one level and a click outside closes it. With nothing typed, **Recent** (the last 3
//! settings or places picked, kept in memory only) comes first, then the actions, then every
//! setting and place (scrolling), each group under its heading. Typing filters them and puts first
//! the group with the best match.
//!
//! | Entry | Return |
//! |---|---|
//! | Action | runs it; Rename… opens the Name cell's field, Move to… the folder picker |
//! | Place | opens Settings there |
//! | Setting, on or off | flips it, the status bar telling so with Undo |
//! | Setting, a Choice | lists its choices ([`Sub`]), the current one ticked; Return sets it |
//!
//! ⇧Return runs an action, a flip or a Choice's option like Return, but the palette stays open, its
//! field empty and the list at the top level, so the next one can be typed at once; for the rest
//! (a place, Rename…, a setting's choices, Show in Settings) it is Return. ⌘Return does nothing.
//!
//! A change from the palette is the same Settings change as one made in Settings: one undo step.
//! Themes' choices end with Show in Settings, which opens Settings at the themes. With nothing
//! matching, Return does nothing. It's one of the overlays (`overlay`): opening it closes the others, and
//! theirs close it.
//!
//! What it offers isn't kept: it's read from the selection, the service's settings and the Active
//! look every frame it's drawn, so it can't go stale. Open and Reveal rest on a look at the disk,
//! taken as it opens, as the menus' do (#307).
//!
//! | state ↓ / event → | `Open`      | `Up`             | `Down { n }`           | `Close`  |
//! |-------------------|-------------|------------------|------------------------|----------|
//! | `Closed`          | `Open { 0 }`| `Closed`         | `Closed`               | `Closed` |
//! | `Open { at }`     | `Open { 0 }`| `Open { at − 1 }`, the first goes to the last (n − 1) | `Open { at + 1 }`, the last goes to the first | `Closed` |
//!
//! Typing leaves the state as it is: the highlight is on the first match again whenever the text
//! changed since an arrow last moved it ([`Palette::at`]).

use std::collections::HashMap;

use rune::{TextEdit, Tx};

use proto::{Settings, TorrentId, TorrentInfo};

use super::settings::{self as st, Control, SERVICE, Switch, Tab};
use super::{Looked, Phantom, details_torrent, look_at_disk, look_at_file, selected_in_pane};
use crate::changes::Target;
use crate::commands::{Command, Context, Focus, InApp, Offer, OnFiles, OnTorrents, Scope, Selected, Sheet, on_files, on_torrents};
use crate::platform::Show;
use crate::shortcuts::{Chord, Named, chord};
use crate::style::saved::{Name, SavedTheme};
use crate::style::theme::{Appearance, Theme};
use crate::ui::Icon;
use crate::windows::Which;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum State {
    #[default]
    Closed,
    /// Open, the `at`-th command highlighted.
    Open { at: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Open,
    /// Up a list of `n` commands.
    Up {
        n: usize,
    },
    /// Down a list of `n` commands.
    Down {
        n: usize,
    },
    /// Return ran a command, Escape, or a click outside.
    Close,
}

fn decide(state: State, event: Event) -> State {
    match (state, event) {
        (_, Event::Open) => State::Open { at: 0 },
        (State::Closed, Event::Up { .. } | Event::Down { .. } | Event::Close) | (State::Open { .. }, Event::Close) => State::Closed,
        (State::Open { at }, Event::Up { n }) => State::Open { at: if n == 0 { 0 } else { (at + n - 1) % n } },
        (State::Open { at }, Event::Down { n }) => State::Open { at: if n == 0 { 0 } else { (at + 1) % n } },
    }
}

/// A setting's choices, while the palette lists them in place of everything else (Return on a
/// Choice setting): its field then filters them.
#[derive(Clone, Debug)]
pub struct Sub {
    pub of: SettingRef,
    /// The setting's name as its entry has it: "Corners", "Tone ☀".
    pub name: String,
    /// What was typed before, put back by Escape.
    before: String,
}

/// The palette: its state, and its field's text.
#[derive(Default)]
pub struct Palette {
    state: State,
    pub query: TextEdit,
    /// The text as it was when an arrow last moved the highlight: once it changes, the highlight is
    /// on the first match again.
    seen: String,
    /// The command highlighted, as last arrowed to, clicked or opened on: the highlight follows it
    /// when rows come and go under it ([`highlighted`]). Meaningful only while `seen` is the text.
    on: Option<Pin>,
    /// The setting whose choices are listed, if any.
    pub sub: Option<Sub>,
    /// The settings and places last picked, newest first, at most [`RECENT`]: in memory only.
    recent: Vec<Kind>,
    /// The saved themes, as Settings had them when the palette opened (it owns them).
    saved: Vec<SavedTheme>,
    /// The row under the pointer, if any. Once the pointer has moved over the list ([`Self::pointed`]), its choice is the one
    /// to preview, never the highlighted one, also as the text or the highlight changes.
    hover: Option<usize>,
    /// The row the pointer last moved over: one that only came under it, as the list moved or opened there, previews
    /// nothing. None since the list opened, or once a key is pressed with no row under the pointer.
    pointed: Option<usize>,
    /// When the choice under the pointer, or else the highlighted one, is previewed, on the window's clock
    /// ([`PREVIEW_AFTER`]); none while that waits for nothing.
    preview_at: Option<f64>,
    /// What Settings' palette knows of the main window's, as it was told when it last asked.
    pub app: AppFacts,
}

/// What the app's commands go by that only the main window has, for Settings' palette.
#[derive(Clone, Debug, Default)]
pub struct AppFacts {
    /// Undo, worded after what it would take back; none with nothing to.
    pub undo: Option<String>,
    /// The status bar has a notice.
    pub notices: bool,
}

/// How many settings and places Recent lists.
const RECENT: usize = 3;

/// What identifies a listed entry: its kind.
type Pin = Kind;

impl Palette {
    pub fn is_open(&self) -> bool {
        self.state != State::Closed
    }

    /// Which command is highlighted, of those listed: the first since the text last changed.
    fn at(&self) -> usize {
        match self.state {
            State::Open { at } if self.query.text == self.seen => at,
            State::Open { .. } | State::Closed => 0,
        }
    }

    /// The command the highlight is pinned to, unless the text changed since.
    fn pinned(&self) -> Option<&Pin> {
        if self.query.text == self.seen { self.on.as_ref() } else { None }
    }

    fn then(&mut self, event: Event) {
        let state = match self.state {
            State::Open { .. } => State::Open { at: self.at() },
            State::Closed => State::Closed,
        };
        self.state = decide(state, event);
        self.seen = self.query.text.clone();
    }

    /// `kind`, a setting or a place, was picked: first in Recent.
    fn remember(&mut self, kind: &Kind) {
        self.recent.retain(|k| k != kind);
        self.recent.insert(0, kind.clone());
        self.recent.truncate(RECENT);
    }
}

/// What an entry acts on: the palette lists them in this order, each under a heading naming it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// The settings and places last picked, with nothing typed.
    Recent,
    /// The choices of one setting, in place of every other group.
    Choices,
    /// The Theme sheet's own commands, in Settings.
    Sheet,
    Torrents,
    Files,
    App,
    /// In Settings, with no sheet open: the settings of the tab shown.
    Here,
    Settings,
    /// One torrent, by its name: after all the others, as its name triggers its entries.
    Of(TorrentId),
}

/// The heading over `group`'s entries, naming the actual selection: the torrent's name or "3
/// torrents", the file's name or "2 files", "Phantom" for the app's, "Settings", "Recent", over
/// a setting's choices the setting's name, and in Settings the sheet's title or the tab's name.
pub fn heading<H: Host>(s: &H, group: Group) -> String {
    match group {
        Group::Sheet | Group::Here | Group::Torrents | Group::Files | Group::Of(_) => s.heading_of(group),
        Group::App => "Phantom".to_owned(),
        Group::Recent => "Recent".to_owned(),
        Group::Settings => "Settings".to_owned(),
        Group::Choices => s.palette().sub.as_ref().map(|sub| sub.name.clone()).unwrap_or_default(),
    }
}

/// The main window's headings: the selection's.
fn main_heading(s: &Phantom, group: Group) -> String {
    match group {
        Group::Torrents => {
            let selected = Selected::of(&s.table, &s.torrents);
            match selected.torrents.as_slice() {
                [t] => t.display_name().to_owned(),
                many => format!("{} torrents", many.len()),
            }
        }
        Group::Files => match selected_in_pane(&s.table, &s.torrents, &s.pane).map(|(_, files)| files) {
            Some(files) if files.len() == 1 => {
                files[0].path.file_name().unwrap_or(files[0].path.as_os_str()).to_string_lossy().into_owned()
            }
            Some(files) => format!("{} files", files.len()),
            None => String::new(),
        },
        Group::Of(id) => s.torrents.iter().find(|t| t.id == id).map(|t| name_apart(s, t)).unwrap_or_default(),
        _ => String::new(),
    }
}

/// Torrent `t`'s name, with its folder where another torrent has the name too: "Spring (2019) — Movies".
fn name_apart(s: &Phantom, t: &TorrentInfo) -> String {
    let name = t.display_name();
    let folder = |t: &TorrentInfo| proto::AbsolutePath::new(t.location.as_deref()?.parent()?).ok();
    let twins = s.torrents.iter().filter(|o| o.id != t.id && o.display_name() == name);
    let folders: Vec<_> = std::iter::once(t).chain(twins).map(folder).collect();
    match folders.as_slice() {
        [Some(_), _, ..] => {
            let offered: Vec<_> = folders.into_iter().flatten().map(|folder| super::recent::Offered { folder, default: false }).collect();
            format!("{name} — {}", super::recent::names(&offered)[0])
        }
        _ => name.to_owned(),
    }
}

/// A setting, by what finds it again: a service setting by its key, a style setting of the Active
/// look by its key and the half it's changed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingRef {
    Service(&'static str),
    /// The saved themes: its choices apply one, its ☀ or ☾ half or both.
    Themes,
    /// Move to…'s second step, the folders to move to: the selected torrents, or this one.
    MoveTo(Option<TorrentId>),
    /// Sort by…'s second step, the columns.
    SortBy,
}

/// Somewhere in Settings. Picked in the main window, it opens Settings there; in Settings, it goes
/// there in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The window, at the tab it was on.
    Settings,
    Tab(Tab),
    /// The editor sheet of the current theme, on Appearance.
    EditTheme,
    /// The App icon's Choose…, with the sheet of every icon open.
    AppIcon,
}

// `fixed()` lists the places by hand, in the order the palette shows them. A new `Place` stops this
// from compiling until it's named here: add it to `fixed()` too.
const _: fn(Place) = |place| match place {
    Place::Settings | Place::Tab(_) | Place::EditTheme | Place::AppIcon => {}
};

/// What an entry is, and so what picking it does.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Action(Command),
    /// A command on one torrent, whatever is selected.
    On(OnTorrents, TorrentId),
    Setting(SettingRef),
    Place(Place),
    /// The editor sheet of a saved theme.
    EditSaved(Name),
    /// One of the choices of the setting whose choices are listed.
    Choice(SettingRef, &'static str),
    /// One of the saved themes' choices: the theme applied, to both halves (`None`) or one.
    Apply(Name, Option<Appearance>),
    /// Last in Themes' choices: the themes in Settings.
    Show,
    /// a folder in Move to…'s second step; none is Choose folder…, the picker.
    Folder(Option<proto::AbsolutePath>),
}

/// One entry as the palette lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub group: Group,
    /// As the selection words it: "Delete 3 torrents (files to the Trash)", "Undo Remove"; a
    /// setting's name.
    pub label: String,
    /// Other names a setting is found by, never shown.
    pub keywords: &'static [&'static str],
    /// Its trigger words: with any, it's listed only once a word typed is in one of them
    /// ([`trigger_match`]); with none, always. The torrent's name, for a command on a torrent that isn't
    /// the selection; a saved theme's, for its editor; else, where the entry's [`Scope`] says so, its
    /// name and keywords ([`registry`]).
    pub triggers: Vec<String>,
    pub hint: Option<String>,
    pub icon: Option<Icon>,
    /// Where a setting or place lives: "Appearance ▸ Edit… ▸ Details".
    pub place: Option<String>,
    /// A setting's value, as it shows on the right: "On", "Small", "6881".
    pub value: Option<String>,
    /// A setting of a few choices: picking it lists them.
    pub has_choices: bool,
    /// The current one of a setting's choices.
    pub selected: bool,
    /// Where it can appear: the windows, and what's open over Settings ([`entries`] filters by it).
    pub scope: Scope,
    /// The tab of Settings it belongs to, for the settings of the tab shown to come first there.
    pub tab: Option<Tab>,
}

impl Entry {
    fn pin(&self) -> Pin {
        self.kind.clone()
    }

    /// What assistive technology reads: the name, the value and where it lives, "Corners, Small,
    /// Appearance, Edit…, Look", then "has choices"; of a torrent's own, its name: "Pause, Debian".
    pub fn read(&self) -> Option<String> {
        let torrent = matches!(self.group, Group::Of(_)).then(|| self.triggers.first()).flatten();
        if self.value.is_none() && self.place.is_none() && torrent.is_none() && !self.has_choices {
            return None;
        }
        let place = self.place.as_deref().map(|p| p.replace(" ▸ ", ", "));
        let mut parts = vec![self.label.clone()];
        parts.extend(torrent.cloned());
        parts.extend(self.value.clone());
        parts.extend(place);
        if self.has_choices {
            parts.push("has choices".to_owned());
        }
        Some(parts.join(", "))
    }
}

/// What a window gives the palette, so that one body of code lists, ranks, navigates and picks for
/// both: Phantom is the main window's, `SettingsWindow` Settings'. What differs between the windows
/// is here and nowhere else: the context the palette is opened in, the commands the window has, the
/// Look its style settings are of, and how acting is done (the main window asks Settings; Settings
/// does it in place).
pub trait Host: Sized + 'static {
    fn palette(&self) -> &Palette;
    fn palette_mut(&mut self) -> &mut Palette;
    /// Whether the window shows: a closed one offers nothing.
    fn shown(&self) -> bool;
    /// The window, Settings' tab and what's open over it, and what the commands' `when` reads.
    fn context(&self) -> Context<'_>;
    /// The commands (`commands`) this window offers now, worded for what they act on.
    fn commands(&self) -> Vec<Entry>;
    /// The service's settings, as this window last had them.
    fn service_settings(&self) -> Option<&Settings>;
    fn saved_themes(&self) -> Vec<SavedTheme>;
    /// The Look the style settings listed are of, and which it is: the current theme, or the one the
    /// Theme sheet over Settings edits.
    fn editing(&self) -> (Target, Theme);
    /// The heading of a group only this window has: the selection's, the sheet's, the tab's.
    fn heading_of(&self, group: Group) -> String;
    /// Shows `shown`, or, with none, the look as it stands, in both windows.
    fn show_preview(&self, shown: Option<&Theme>);
    /// Just before the palette opens: what it lists depends on a look at the world, and the other
    /// window's palette (if it's open) goes.
    fn opening(&mut self);
    /// The palette is open: asks for what it shows, the service's settings and the saved themes.
    fn opened(&mut self);
    /// The groups whose entries have triggers, for a `query` that isn't empty. Beside [`Host::commands`],
    /// as there may be a thousand: only what's listed is made.
    fn triggered(&self, _query: &str) -> Triggered {
        Triggered::default()
    }
    /// Runs a command, on torrent `on` if it's one's rather than the selection's; `to` is the folder Move
    /// to… was given in its second step.
    fn run_command(&mut self, command: Command, on: Option<TorrentId>, to: Option<proto::AbsolutePath>, tx: &mut Tx);
    /// A place: Settings there. From Settings itself, it goes there in place.
    fn open_place(&mut self, place: Place, tx: &mut Tx);
    /// A saved theme's editor, in Settings.
    fn edit_saved(&mut self, name: Name);
    /// Return on a setting of a few choices: they're listed.
    fn choose_step(&mut self, of: SettingRef, name: String, tx: &mut Tx) {
        choose_step(self, of, name, tx);
    }
    /// The saved themes' section, in Settings: the main window opens Settings there, Settings goes
    /// there where it is.
    fn show_themes(&mut self, tx: &mut Tx);
    /// Flips a service switch.
    fn flip_switch(&mut self, switch: Switch, name: &str);
    fn apply_theme(&mut self, name: Name, half: Option<Appearance>);
    /// Says what was changed, with Undo where the window has a status bar. `names` are the names a
    /// person gave, which the line leaves out: the notice's list has them ("" for none).
    fn tell(&mut self, words: String, names: &str);
    /// ⌘Z: the app's undo.
    fn undo(&mut self);
    /// The folders Move to… offers, as named, and whether each is the default.
    fn move_folders(&self) -> Vec<(String, proto::AbsolutePath, bool)> {
        Vec::new()
    }
    /// The columns Sort by… offers, with the one sorted by ticked.
    fn sort_columns(&self) -> Vec<(&'static str, String, bool)> {
        Vec::new()
    }
    /// Sorts by the column `id`.
    fn sort_by_column(&mut self, _id: &'static str) {}
}

/// What of the [`Host::triggered`] groups is listed: best match first.
#[derive(Default)]
pub struct Triggered {
    pub entries: Vec<Entry>,
    /// They match as typed, with no typo ([`matched`]).
    pub exact: bool,
    /// Said under the list where it holds only the first of the groups that match: "4 of 312 torrents".
    pub cut: Option<String>,
}

/// Past this many rows, no other triggered group is listed: more of its name finds it sooner.
const TRIGGERED_ROWS: usize = 50;

/// The torrents' own groups: each torrent whose name a word of `query` is in, but the one selected alone,
/// with the commands that match and can be done to it now. Whether Open and Reveal find anything is
/// looked at once they're picked. The names are matched first, the commands once for each way the words
/// are in a name, and entries made only for the groups listed.
fn torrents_triggered(s: &Phantom, query: &str) -> Triggered {
    let alone = details_torrent(&s.table, &s.torrents).map(|t| t.id);
    // Rename… is the details pane's to offer, which only shows with one torrent selected (ADR 0013).
    let offers = |c: &OnTorrents| s.mounted.offers(*c) || (*c == OnTorrents::Rename && alone.is_none());
    let shown: Vec<OnTorrents> = OnTorrents::ALL.into_iter().filter(offers).collect();
    let mut found: HashMap<TriggerMatch, Vec<(i64, bool, OnTorrents)>> = HashMap::new();
    let mut ctx = Context { files: None, mounted: None, ..Context::main(s, Focus::List) };
    ctx.looked = Looked::default().assuming_there(s.torrents.iter().map(|t| t.id));
    let mut groups = Vec::new();
    for t in s.torrents.iter().filter(|t| Some(t.id) != alone) {
        let Some(hit) = trigger_match(query, &[t.display_name()]) else { continue };
        let commands = found.entry(hit).or_insert_with_key(|hit| {
            let ranked = shown.iter().filter_map(|c| {
                let (rank, typo) = matched(query, &c.wording(1, true), c.spec().keywords, TORRENT_WORDS, Some(hit))?;
                Some((rank, typo, *c))
            });
            let mut ranked: Vec<_> = ranked.collect();
            ranked.sort_by_key(|(rank, ..)| -rank);
            ranked
        });
        ctx.selected.torrents = vec![t];
        let can: Vec<_> = commands.iter().filter(|(.., c)| Command::from(*c).enabled(&ctx)).copied().collect();
        groups.extend((!can.is_empty()).then_some((t, can)));
    }
    let exact = groups.iter().any(|(_, can)| can.iter().any(|(_, typo, _)| !typo));
    if exact {
        groups.iter_mut().for_each(|(_, can)| can.retain(|(_, typo, _)| !typo));
        groups.retain(|(_, can)| !can.is_empty());
    }
    groups.sort_by_key(|(_, can)| -can[0].0);
    let (mut entries, mut listed) = (Vec::new(), 0);
    for (t, can) in &groups {
        if entries.len() >= TRIGGERED_ROWS {
            break;
        }
        listed += 1;
        let (name, can_delete) = (name_apart(s, t), t.actions.does(proto::Action::Delete));
        entries.extend(can.iter().map(|(.., c)| Entry {
            kind: Kind::On(*c, t.id),
            triggers: vec![name.clone()],
            // Its key would act on the selection.
            hint: None,
            ..command_entry(Command::Torrents(*c), &ctx, Group::Of(t.id), c.wording(1, can_delete))
        }));
    }
    Triggered { entries, exact, cut: (listed < groups.len()).then(|| client::display::app::torrents_listed(listed, groups.len())) }
}

/// `command` as the palette lists it in `ctx`, worded `label`.
pub(crate) fn command_entry(command: Command, ctx: &Context, group: Group, label: String) -> Entry {
    Entry {
        kind: Kind::Action(command),
        group,
        label,
        keywords: command.spec().keywords,
        triggers: Vec::new(),
        hint: command.hint(ctx),
        icon: command.spec().icon,
        place: None,
        value: None,
        has_choices: false,
        selected: false,
        scope: command.scope(),
        tab: None,
    }
}

/// The actions available now, in the list's order: the selected torrents', the selected files'
/// (while the Files list shows some selected), then the app's. Move to… (which asks for a folder)
/// is followed by "Move to <folder>" for each folder Move to ▸ offers.
pub fn offered(s: &Phantom) -> Vec<Entry> {
    let offered = on_torrents(s);
    let can_delete = offered.contains(&OnTorrents::Delete);
    let ctx = Context::main(s, Focus::List);
    let entry = |c, group, label| command_entry(c, &ctx, group, label);
    let mut entries = Vec::new();
    for c in offered {
        entries.push(entry(Command::Torrents(c), Group::Torrents, c.wording(ctx.selected.counted(c), can_delete)));
    }
    // Worded as the file menu words them, but for the priorities ([`label_of`]).
    entries.extend(on_files(s).into_iter().map(|c| entry(Command::Files(c), Group::Files, label_of(c))));
    entries.extend(app_commands(&ctx, |c| c.wording(s)));
    entries
}

/// The app's commands Enabled in `ctx`, the same in both windows, each worded by `label`. A tab of the
/// details is the selected torrent's; Sort by… is a row that opens its columns.
pub(crate) fn app_commands(ctx: &Context, label: impl Fn(InApp) -> String) -> Vec<Entry> {
    // The palette never lists the command that opens it.
    let app = InApp::ALL.into_iter().filter(|c| *c != InApp::Palette && Command::App(*c).offer(ctx) == Offer::Enabled);
    app.map(|c| {
        let group = if matches!(c, InApp::ShowTab(_)) { Group::Torrents } else { Group::App };
        let entry = command_entry(Command::App(c), ctx, group, label(c));
        match c {
            InApp::SortBy => Entry { kind: Kind::Setting(SettingRef::SortBy), has_choices: true, ..entry },
            _ => entry,
        }
    })
    .collect()
}

/// A file command's label in the palette: the priorities say what they set, as the file menu's
/// title does over them.
fn label_of(c: OnFiles) -> String {
    match c {
        OnFiles::Priority(p) => client::display::app::priority_command(p),
        _ => c.spec().name.to_owned(),
    }
}

// ---- Settings and places ----

fn setting_entry(label: String, kind: Kind, place: String, value: Option<String>, keywords: &'static [&'static str]) -> Entry {
    Entry {
        kind,
        group: Group::Settings,
        label,
        keywords,
        triggers: Vec::new(),
        hint: None,
        icon: None,
        place: Some(place),
        value,
        has_choices: false,
        selected: false,
        scope: Scope::CLOSED,
        tab: None,
    }
}

fn on_off(on: bool) -> String {
    if on { "On" } else { "Off" }.to_owned()
}

/// A service setting's value as the palette shows it: "On", "6881", "Unlimited", a folder's name.
fn service_value(setting: &st::ServiceSetting, settings: &proto::Settings) -> String {
    match setting.name {
        proto::SettingName::DefaultDestination => settings
            .default_destination
            .as_ref()
            .and_then(|f| f.file_name())
            .map_or("None".to_owned(), |n| n.to_string_lossy().into_owned()),
        proto::SettingName::Upnp => on_off(settings.upnp),
        proto::SettingName::StartNewTorrents => on_off(settings.start_new_torrents),
        proto::SettingName::KeepAwake => on_off(settings.keep_awake),
        name => {
            let mut value = client::display::settings::setting_value(name, settings);
            if let Some(first) = value.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            value
        }
    }
}

/// A place, or the themes, which have no registry of their own: each is declared here once,
/// with where it can appear.
struct Fixed {
    kind: Kind,
    label: &'static str,
    /// Where it lives, muted after its name.
    under: Option<&'static str>,
    hint: Option<Chord>,
    keywords: &'static [&'static str],
    choices: bool,
    scope: Scope,
    tab: Option<Tab>,
}

/// What a tab is also found by: what it holds, and "settings" and its synonyms, which find every page.
fn tab_keywords(tab: Tab) -> &'static [&'static str] {
    match tab {
        Tab::General => &["settings", "preferences", "options", "basic"],
        Tab::Network => &["settings", "preferences", "options", "connection", "internet", "speed"],
        Tab::Appearance => &["settings", "preferences", "options", "look", "theme", "skin", "colors", "style"],
    }
}

/// Themes changes the look under the App icon's sheets and leaves them as they are; over a theme's sheet
/// it would replace what was edited there.
const THEMES_SCOPE: Scope = Scope { sheets: &[Sheet::Closed, Sheet::AppIcon, Sheet::Customize], ..Scope::CLOSED };

/// The places, the tabs (one for each of [`Tab::ALL`]) and the themes, in the order the palette
/// lists them.
fn fixed() -> Vec<Fixed> {
    let place = |kind, label, under, hint, keywords, scope, tab| Fixed { kind, label, under, hint, keywords, choices: false, scope, tab };
    let mut out = vec![place(
        Kind::Place(Place::Settings),
        "Settings…",
        None,
        Some(chord(Named::Letter(','), true, false)),
        &["preferences", "options"] as &'static [&'static str],
        // The window it opens is the one you're in.
        Scope::MAIN,
        None,
    )];
    out.extend(Tab::ALL.into_iter().map(|tab| {
        place(Kind::Place(Place::Tab(tab)), tab.label(), Some("Settings"), None, tab_keywords(tab), Scope::CLOSED.triggered_by_name(), None)
    }));
    out.push(place(
        Kind::Place(Place::AppIcon),
        client::display::app::app_icon_place(),
        Some("Appearance"),
        None,
        &["dock", "logo"],
        Scope::CLOSED,
        Some(Tab::Appearance),
    ));
    out.push(Fixed {
        choices: true,
        ..place(
            Kind::Setting(SettingRef::Themes),
            "Themes",
            Some("Appearance"),
            None,
            &["saved", "look", "looks", "skin", "styles", "apply"],
            THEMES_SCOPE,
            Some(Tab::Appearance),
        )
    });
    out.push(place(
        Kind::Place(Place::EditTheme),
        "Edit…",
        Some("Appearance ▸ Current theme"),
        None,
        &["current", "active", "look", "customize", "theme", "colors", "palette", "skin", "preset"],
        Scope::CLOSED,
        Some(Tab::Appearance),
    ));
    out
}

/// Every entry the palette can list anywhere, whatever the context: the window's commands
/// ([`Host::commands`], from `commands`), the places, a saved theme's editor for each, then the on and
/// off settings from their table ([`SERVICE`]). Each says where it applies, and one that's
/// [triggered by its name](Scope::triggered_by_name) has its triggers.
pub(crate) fn registry<H: Host>(s: &H) -> Vec<Entry> {
    let mut out = s.commands();
    out.extend(fixed().into_iter().map(|f| Entry {
        place: f.under.map(str::to_owned),
        hint: f.hint.map(Chord::hint),
        has_choices: f.choices,
        scope: f.scope,
        tab: f.tab,
        ..setting_entry(f.label.to_owned(), f.kind, String::new(), None, f.keywords)
    }));
    for setting in &SERVICE {
        // Only the on/off ones: they do something at once. A typed value is found in Settings itself.
        if !matches!(setting.control, Control::Switch(_)) {
            continue;
        }
        let value = s.service_settings().map(|settings| service_value(setting, settings));
        out.push(Entry {
            tab: Some(setting.tab),
            scope: setting.scope.triggered_by_name(),
            ..setting_entry(
                setting.label().to_owned(),
                Kind::Setting(SettingRef::Service(setting.key)),
                setting.tab.label().to_owned(),
                value,
                setting.keywords,
            )
        });
    }
    out.extend(s.saved_themes().into_iter().map(|saved| {
        let name = saved.name.as_str().to_owned();
        Entry {
            scope: Scope::CLOSED.triggered_by_name(),
            triggers: vec![name.clone()],
            tab: Some(Tab::Appearance),
            ..setting_entry(client::display::app::edit_theme(&name), Kind::EditSaved(saved.name), "Appearance".to_owned(), None, &[])
        }
    }));
    for e in out.iter_mut().filter(|e| e.scope.triggered_by_name && e.triggers.is_empty()) {
        e.triggers = std::iter::once(e.label.as_str()).chain(e.keywords.iter().copied()).map(str::to_owned).collect();
    }
    out
}

/// What the palette lists in this context: the entries of the [`registry`] in their scope here, the
/// commands among them Enabled ([`Host::commands`]). The same function for every window, tab and
/// sheet.
pub fn entries<H: Host>(s: &H) -> Vec<Entry> {
    if !s.shown() {
        return Vec::new();
    }
    let ctx = s.context();
    let at_tab = ctx.window == Which::Settings && ctx.sheet == Sheet::Closed;
    registry(s)
        .into_iter()
        .filter(|e| e.scope.holds(ctx.window, ctx.sheet))
        .map(|e| match e.group == Group::Settings && at_tab && e.tab == Some(ctx.tab) {
            // In Settings, the settings of the tab shown come before the rest, under its name: the
            // place a row names is then said once.
            true => Entry { group: Group::Here, place: e.place.filter(|p| *p != ctx.tab.label()), ..e },
            false => e,
        })
        .collect()
}

/// The settings and places of this context: [`entries`], but the commands.
#[cfg(test)]
pub fn settings_entries<H: Host>(s: &H) -> Vec<Entry> {
    entries(s).into_iter().filter(|e| !matches!(e.kind, Kind::Action(_))).collect()
}

/// The choices of the setting listed, the current one ticked, then Show in Settings.
fn choices<H: Host>(s: &H, sub: &Sub) -> Vec<Entry> {
    let entry = |kind: Kind, label: &str, hint: Option<&str>, selected: bool| Entry {
        kind,
        group: Group::Choices,
        label: label.to_owned(),
        keywords: &[],
        triggers: Vec::new(),
        hint: hint.map(str::to_owned),
        icon: selected.then_some(Icon::Check),
        place: None,
        value: None,
        has_choices: false,
        selected,
        scope: Scope::EVERYWHERE,
        tab: None,
    };
    let mut out: Vec<Entry> = match sub.of {
        SettingRef::Themes => s
            .saved_themes()
            .iter()
            .flat_map(|p| [(None, ""), (Some(Appearance::Light), " ☀"), (Some(Appearance::Dark), " ☾")].map(|(half, mark)| (p, half, mark)))
            .map(|(p, half, mark)| {
                let label = format!("{}{}", p.name.as_str(), if half.is_none() { " ◐" } else { mark });
                entry(Kind::Apply(p.name.clone(), half), &label, None, false)
            })
            .collect(),
        SettingRef::Service(_) => return Vec::new(),
        SettingRef::MoveTo(_) => {
            let mut out: Vec<Entry> = s
                .move_folders()
                .into_iter()
                .map(|(name, folder, default)| {
                    let value = default.then(|| client::display::moving::default_folder().to_owned());
                    Entry { value, ..entry(Kind::Folder(Some(folder)), &name, None, false) }
                })
                .collect();
            out.push(entry(Kind::Folder(None), "Choose folder…", None, false));
            return out;
        }
        SettingRef::SortBy => {
            return s.sort_columns().into_iter().map(|(id, title, on)| entry(Kind::Choice(sub.of, id), &title, None, on)).collect();
        }
    };
    // Showing a setting would close a sheet over Settings: under one, the row isn't offered.
    if s.context().sheet == Sheet::Closed {
        out.push(entry(Kind::Show, client::display::app::show_in_settings(), None, false));
    }
    out
}

/// How many choices `sub`'s setting has, whatever's typed (Show in Settings isn't one).
pub fn choices_count<H: Host>(s: &H, sub: &Sub) -> usize {
    choices(s, sub).iter().filter(|e| matches!(e.kind, Kind::Choice(..) | Kind::Apply(..) | Kind::Folder(_))).count()
}

/// What the palette lists for its text: the [`entries`] of this context whose name or keywords match
/// it, group by group (a global ranking would scatter a group's heading over the list), best first
/// within a group, in the list's order among equals; while typing, the group with the best match
/// first. With nothing typed: Recent, then the window's own groups (the selection's commands, or in
/// Settings the sheet's, or the tab's settings), then every setting and place. A group with no match
/// has no heading. Then the triggered groups ([`Host::triggered`]), once something's typed. In a
/// setting's choices ([`Sub`]): its choices that match, best first.
pub fn listed<H: Host>(s: &H) -> Vec<Entry> {
    listed_and_cut(s).0
}

/// [`listed`], and what's said under it where it isn't all ([`Triggered::cut`]).
pub fn listed_and_cut<H: Host>(s: &H) -> (Vec<Entry>, Option<String>) {
    let query = s.palette().query.text.trim();
    if let Some(sub) = &s.palette().sub {
        let mut scored: Vec<(i64, usize, Entry)> =
            choices(s, sub).into_iter().enumerate().filter_map(|(i, e)| score(query, &e.label).map(|sc| (sc as i64, i, e))).collect();
        scored.sort_by_key(|(sc, i, _)| (-sc, *i));
        return (scored.into_iter().map(|(_, _, e)| e).collect(), None);
    }
    let all = entries(s);
    let matches = |e: &Entry| {
        let hit = (!e.triggers.is_empty()).then(|| {
            let hit = trigger_match(query, &e.triggers);
            // A torrent's and a saved theme's name is found by any part of it; an entry's own words
            // only from a word's start, else "ren" would list each page by "preferences".
            match e.kind {
                Kind::EditSaved(_) => hit,
                _ => hit.and_then(TriggerMatch::at_word_starts),
            }
        });
        if hit == Some(None) { None } else { matched(query, &e.label, e.keywords, &e.section(), hit.flatten().as_ref()) }
    };
    if query.is_empty() {
        let recent: Vec<Entry> = s
            .palette()
            .recent
            .iter()
            .filter_map(|k| all.iter().find(|e| e.kind == *k))
            .map(|e| Entry { group: Group::Recent, ..e.clone() })
            .collect();
        // What Recent lists isn't listed again: one entry, one row.
        let mut scored: Vec<(i64, usize, Entry)> = all
            .into_iter()
            .enumerate()
            .filter(|(_, e)| matches(e).is_some() && !recent.iter().any(|r| r.kind == e.kind))
            .map(|(i, e)| (0, i, e))
            .collect();
        scored.splice(0..0, recent.into_iter().map(|e| (0, 0, e)));
        scored.sort_by_key(|(sc, i, e)| (e.group, -sc, *i));
        return (scored.into_iter().map(|(_, _, e)| e).collect(), None);
    }
    let mut triggered = s.triggered(query);
    let mut found: Vec<(i64, bool, usize, Entry)> =
        all.into_iter().enumerate().filter_map(|(i, e)| matches(&e).map(|(sc, typo)| (sc, typo, i, e))).collect();
    // A typo is only forgiven where nothing matches as typed: "stop" lists no entry one edit away.
    if found.iter().any(|(_, typo, ..)| !typo) || triggered.exact {
        found.retain(|(_, typo, ..)| !typo);
        if !triggered.exact {
            triggered = Triggered::default();
        }
    }
    let mut scored: Vec<(i64, usize, Entry)> = found.into_iter().map(|(sc, _, i, e)| (sc, i, e)).collect();
    // The group with the best match first.
    let best = |g: Group| scored.iter().filter(|(_, _, e)| e.group == g).map(|(sc, ..)| *sc).max().unwrap_or(0);
    let ranks: Vec<(Group, i64)> =
        [Group::Sheet, Group::Torrents, Group::Files, Group::App, Group::Here, Group::Settings].into_iter().map(|g| (g, best(g))).collect();
    let rank = |g: Group| -ranks.iter().find(|(x, _)| *x == g).map_or(0, |(_, b)| *b);
    scored.sort_by_key(|(sc, i, e)| (rank(e.group), e.group, -sc, *i));
    (scored.into_iter().map(|(_, _, e)| e).chain(triggered.entries).collect(), triggered.cut)
}

/// [`matched`]'s rank alone, for the tests.
#[cfg(test)]
pub fn matching(query: &str, name: &str, keywords: &[&str], section: &str) -> Option<i64> {
    matched(query, name, keywords, section, None).map(|(rank, _)| rank)
}

/// How each word of a query is in an entry's trigger words, wherever it is there: the whole of one, the start of one, or inside one (the second to the fourth of [`matched`]'s tiers).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TriggerMatch(Vec<Option<usize>>);

impl TriggerMatch {
    /// Without the words that are only inside one; none if that leaves nothing.
    pub fn at_word_starts(mut self) -> Option<TriggerMatch> {
        self.0.iter_mut().for_each(|tier| *tier = tier.filter(|&tier| tier < 3));
        self.0.iter().any(Option::is_some).then_some(self)
    }
}

/// How `query`'s words are in `triggers`, each by the trigger it's best in; none where none is in any,
/// and so for an empty query: an entry with those triggers isn't listed. No typos: a word is in one as
/// typed.
pub fn trigger_match<T: AsRef<str>>(query: &str, triggers: &[T]) -> Option<TriggerMatch> {
    let triggers: Vec<String> = triggers.iter().map(|w| w.as_ref().to_lowercase()).collect();
    let word_ends = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let tier = |word: &str| {
        let word = word.to_lowercase();
        let at = triggers.iter().flat_map(|t| {
            t.match_indices(&word).map(|(at, _)| {
                let (before, after) = (&t[..at], &t[at + word.len()..]);
                match (word_ends(before.chars().next_back()), word_ends(after.chars().next())) {
                    (true, true) => 1,
                    (true, false) => 2,
                    (false, _) => 3,
                }
            })
        });
        at.min()
    };
    let words: Vec<Option<usize>> = query.split_whitespace().map(tier).collect();
    words.iter().any(Option::is_some).then_some(TriggerMatch(words))
}

/// How `query` matches an entry, if it does: the one function for commands and settings.
///
/// The query is split into words; each must match something of the entry or it isn't listed. A word
/// matches at the best of these tiers:
/// 1. the name, by letters anchored to its words ([`anchored`]): a whole word, a word's start
///    ("sto" in Stop) or initials and word-start runs ("cml", "comli" for Copy magnet link);
/// 2. a `keyword` or a word of the entry's `section` (its group or place: "torrent", "Appearance"),
///    whole;
/// 3. the start of one of those: "sto" is "stop";
/// 4. the name by letters scattered inside its words ([`name_score`]: in order, the first starting
///    a word): "start" in Stop seeding at ratio;
/// 5. a typo ([`typo`]) of the start or the whole of a name word, keyword or section word.
///
/// An entry with triggers (`trigger`: how the words are in them, [`trigger_match`]) has those to match too, in tiers
/// 2, 3 and 4 by the whole of a word, its start, and anywhere inside one; a word of the query has to.
/// Where only the triggers matched, entries of the same triggers rank alike, and so keep their order.
///
/// The rank, higher first: how many query words were of tier 1, then 2, 3, 4; then how many begin
/// the name (its first word starts with them); then how many were whole words; then the name's
/// letters score ([`score`]), then the fewer words in the name (split at spaces, so ☀ is one).
/// Entries that rank alike keep the order they're listed in with nothing typed. A typo adds
/// nothing: it never outranks a real match. `Some((0, false))` for no words. The bool says whether
/// a word took a [`typo`].
pub fn matched(query: &str, name: &str, keywords: &[&str], section: &str, trigger: Option<&TriggerMatch>) -> Option<(i64, bool)> {
    #[cfg(test)]
    MATCHED.set(MATCHED.get() + 1);
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    let (name_words, section_words) = (words(name), words(section));
    let others: Vec<String> = keywords.iter().flat_map(|k| words(k)).chain(section_words).collect();
    let (mut tiers, mut begins, mut whole, mut letters, mut typos) = ([0i64; 4], 0i64, 0i64, 0i64, false);
    let mut by_name = 0;
    let (count, mut by_trigger) = (query.split_whitespace().count(), 0);
    for (at, word) in query.split_whitespace().enumerate() {
        let word = word.to_lowercase();
        let in_name = name_score(&word, name);
        let tier = if in_name.is_some() && anchored(&word, name) {
            Some(0)
        } else if others.contains(&word) {
            Some(1)
        } else if others.iter().any(|o| o.starts_with(&word)) {
            Some(2)
        } else if in_name.is_some() {
            Some(3)
        } else {
            None
        };
        let in_trigger = trigger.and_then(|TriggerMatch(words)| words[at]).filter(|t| tier.is_none_or(|tier| *t < tier));
        match in_trigger.or(tier) {
            Some(t) if in_trigger.is_some() => {
                (tiers[t], by_trigger) = (tiers[t] + 1, by_trigger + 1);
                whole += (t == 1) as i64;
            }
            Some(t) => {
                tiers[t] += 1;
                begins += name_words.first().is_some_and(|w| w.starts_with(&word)) as i64;
                whole += (name_words.contains(&word) || others.contains(&word)) as i64;
                if let (Some(sc), true) = (in_name, t == 0 || t == 3) {
                    by_name += 1;
                    letters += sc as i64;
                }
            }
            None if name_words.iter().chain(&others).any(|w| typo(&word, w)) => typos = true,
            None => return None,
        }
    }
    // Every word in the name: the whole query's letters in it, which an entry that only its words
    // each match doesn't have.
    if by_name > 0 && by_name == count {
        letters = name_score(query, name).map_or(letters, |sc| 200 + sc as i64);
    }
    // Under the same letters, the name of fewer words first: a short name is about what was typed, a
    // longer one only has it. Not where only triggers matched: a torrent's name says nothing about
    // which of its commands was meant, so they keep the menu's order.
    let fewer = if count > 0 && by_trigger == count { 0 } else { 99 - name.split_whitespace().count().min(99) as i64 };
    // Two digits for each count and three each for the letters and the words, so that no term
    // reaches the one before it.
    let counts = tiers.into_iter().chain([begins, whole]).fold(0, |all, n| all * 100 + n.min(99));
    let rank = counts * 1_000_000 + letters.min(999) * 1_000 + fewer;
    Some((rank, typos))
}

#[cfg(test)]
thread_local! {
    /// How often [`matched`] ran.
    pub static MATCHED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether `word` is a typo of `target`: within the edits its length allows (under 4 letters none, 4
/// to 7 one, 8 or more two) of the whole `target` or of its start as long as `word`, so a half-typed
/// word with a typo still matches ("vrif" is "verify").
fn typo(word: &str, target: &str) -> bool {
    let word: Vec<char> = word.chars().collect();
    let target: Vec<char> = target.chars().collect();
    let allowed = match word.len() {
        0..=3 => return false,
        4..=7 => 1,
        _ => 2,
    };
    let cut = &target[..word.len().min(target.len())];
    distance(&word, &target).min(distance(&word, cut)) <= allowed
}

/// The Damerau–Levenshtein distance (optimal string alignment): the fewest insertions, deletions,
/// substitutions and swaps of two neighbours turning `a` into `b`.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = (a[i - 1] != b[j - 1]) as usize;
            d[i][j] = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// The section of a torrent's commands.
const TORRENT_WORDS: &str = "torrent torrents";

impl Entry {
    /// The words of what it's under, which a query word can match: a command's group ("torrent",
    /// "file", "Phantom"), a setting's or place's place ("Appearance ▸ Edit… ▸ Details") and "settings".
    pub fn section(&self) -> String {
        match self.group {
            Group::Torrents | Group::Of(_) => TORRENT_WORDS.to_owned(),
            Group::Files => "file files".to_owned(),
            Group::App => "phantom app".to_owned(),
            Group::Sheet => "theme look".to_owned(),
            Group::Recent | Group::Choices => String::new(),
            Group::Here | Group::Settings => format!("{} settings", self.place.as_deref().unwrap_or_default()),
        }
    }
}

/// How well `label` matches `query`, if it does: each of the query's letters (any case, spaces
/// ignored) in order in it, the best way of placing them. A letter starting a word scores most, then
/// one right after the last; a match from the label's first letter more still. `Some(0)` for an
/// empty query.
fn score(query: &str, label: &str) -> Option<i32> {
    align(query, label, false)
}

/// How well `query` matches `name` by its letters: [`score`], with the first letter starting a word
/// of the name, so "opy" doesn't find Copy.
pub fn name_score(query: &str, name: &str) -> Option<i32> {
    align(query, name, true)
}

/// The best placing of `query`'s letters in `label`, by a small table over the label's positions
/// (names are short): `best[i][j]` is the best score of the first `i + 1` letters with the last at
/// position `j`.
fn align(query: &str, label: &str, first_starts_word: bool) -> Option<i32> {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    let label: Vec<char> = label.chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return Some(0);
    }
    let starts_word = |j: usize| j == 0 || !label[j - 1].is_alphanumeric();
    let mut best: Vec<Option<i32>> = vec![None; label.len()];
    for (i, q) in query.iter().enumerate() {
        let mut next: Vec<Option<i32>> = vec![None; label.len()];
        for j in (0..label.len()).filter(|j| label[*j] == *q) {
            let gain = |adjacent: bool| 1 + if starts_word(j) { 4 } else { 0 } + if adjacent { 3 } else { 0 } + if j == 0 { 4 } else { 0 };
            next[j] = if i == 0 {
                (!first_starts_word || starts_word(j)).then(|| gain(false))
            } else {
                let after_run = j.checked_sub(1).and_then(|k| best[k]).map(|sc| sc + gain(true));
                let after_gap = (0..j.saturating_sub(1)).filter_map(|k| best[k]).max().map(|sc| sc + gain(false));
                after_run.max(after_gap)
            };
        }
        best = next;
    }
    best.into_iter().flatten().max()
}

/// Whether `query`'s letters can be placed in `name` anchored to its words: each letter starts a
/// word, or follows the one before it inside a run that began at a word's start. Initials ("cml"),
/// word-start runs ("comli") and a word's start ("sto") are; letters inside words ("start" in Stop
/// seeding at ratio) aren't.
fn anchored(query: &str, name: &str) -> bool {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    let label: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return true;
    }
    let starts_word = |j: usize| j == 0 || !label[j - 1].is_alphanumeric();
    let mut ok = vec![false; label.len()];
    for (i, q) in query.iter().enumerate() {
        let mut next = vec![false; label.len()];
        for j in (0..label.len()).filter(|j| label[*j] == *q) {
            next[j] = if i == 0 {
                starts_word(j)
            } else {
                j.checked_sub(1).is_some_and(|k| ok[k]) || (starts_word(j) && ok[..j].iter().any(|b| *b))
            };
        }
        ok = next;
    }
    ok.into_iter().any(|b| b)
}

/// ⌘P: opens over whatever else was open, the field empty and focused, the first command
/// highlighted; the window takes a look at what the list rests on ([`Host::opening`]) and asks for
/// what its values show ([`Host::opened`]).
pub fn open<H: Host>(s: &mut H) {
    s.opening();
    let p = s.palette_mut();
    p.sub = None;
    p.query = TextEdit::new("");
    p.query.focused = true;
    p.then(Event::Open);
    (p.hover, p.pointed) = (None, None);
    let first = listed(s).first().map(Entry::pin);
    s.palette_mut().on = first;
    s.opened();
}

/// The palette on the second step of `of`, as Return on its row leaves it (stills and tests).
#[cfg(feature = "headless")]
pub fn enter_step(s: &mut Phantom, of: SettingRef, name: &str) {
    let p = &mut s.palette;
    p.query = TextEdit::new("");
    p.query.focused = true;
    p.sub = Some(Sub { of, name: name.to_owned(), before: String::new() });
    let list = listed(s);
    s.palette.state = State::Open { at: 0 };
    s.palette.seen = String::new();
    s.palette.on = list.first().map(Entry::pin);
}

/// Escape or a click outside. The focus goes back to what had it, or nowhere: no `Tx::blur` here, which Rune takes to mean nowhere.
pub fn dismiss<H: Host>(s: &mut H, _: &mut Tx) {
    close(s);
}

/// [`dismiss`]ed, a command picked, or another overlay opening.
pub fn close<H: Host>(s: &mut H) {
    let p = s.palette_mut();
    p.sub = None;
    (p.hover, p.pointed) = (None, None);
    preview_none(s);
    let p = s.palette_mut();
    p.then(Event::Close);
    p.query = TextEdit::default();
}

/// Escape: back one level. From a setting's choices, to the list, with the text typed before it
/// back; from the list, it closes.
pub fn back<H: Host>(s: &mut H, tx: &mut Tx) {
    match s.palette_mut().sub.take() {
        Some(sub) => {
            let p = s.palette_mut();
            (p.hover, p.pointed) = (None, None);
            p.query = TextEdit::new(sub.before);
            p.query.focused = true;
            p.state = State::Open { at: 0 };
            p.seen = String::new();
            p.on = None;
            let list = listed(s);
            let p = s.palette_mut();
            p.state = State::Open { at: 0 };
            p.seen = p.query.text.clone();
            p.on = list.first().map(Entry::pin);
            preview_none(s);
        }
        None => dismiss(s, tx),
    }
}

/// Which of the `listed` commands is highlighted: the one the highlight is pinned to, wherever it
/// has moved to since; if that one is gone (or none is pinned), the row at the position it had,
/// or the last row when the list has shrunk past it, so the highlight lands on a neighbour.
pub fn highlighted<H: Host>(s: &H) -> usize {
    let list = listed(s);
    let pinned = s.palette().pinned().and_then(|c| list.iter().position(|e| e.pin() == *c));
    pinned.unwrap_or_else(|| s.palette().at().min(list.len().saturating_sub(1)))
}

/// Pins the highlight to what is highlighted now, before an arrow moves it from there.
fn settle<H: Host>(s: &mut H) -> Vec<Entry> {
    let (list, at) = (listed(s), highlighted(s));
    let p = s.palette_mut();
    p.state = State::Open { at };
    p.seen = p.query.text.clone();
    p.on = list.get(at).map(Entry::pin);
    list
}

fn arrow<H: Host>(s: &mut H, tx: &mut Tx, event: impl FnOnce(usize) -> Event) {
    let list = settle(s);
    let p = s.palette_mut();
    p.then(event(list.len()));
    let at = p.at();
    p.on = list.get(at).map(Entry::pin);
    preview_later(s, tx);
    tx.scroll_into_view(row_key(at));
}

/// The Look as picking `entry` would leave it, for the preview: a saved theme applied.
fn candidate<H: Host>(s: &H, entry: &Entry) -> Option<Theme> {
    let active = s.editing().1;
    let theme = match &entry.kind {
        Kind::Apply(name, half) => {
            let saved = s.saved_themes().into_iter().find(|p| p.name == *name)?;
            let mut theme = active.clone();
            for a in half.map_or(Appearance::BOTH.to_vec(), |h| vec![h]) {
                *theme.get_mut(a) = saved.theme.get(a).clone();
            }
            theme
        }
        _ => return None,
    };
    (theme != active).then_some(theme)
}

/// How long a theme's row is the one picked or pointed at before the theme is previewed.
pub const PREVIEW_AFTER: f64 = 1.5;

/// The choice picked or pointed at is another one: if it's a theme, it's previewed [`PREVIEW_AFTER`] from now
/// ([`follow`]), and what's shown stays until then. Called wherever the highlight or the pointer moves.
fn preview_later<H: Host>(s: &mut H, tx: &Tx) {
    let p = s.palette_mut();
    let themes = p.sub.as_ref().is_some_and(|sub| sub.of == SettingRef::Themes);
    // A key's, with no row under the pointer.
    p.pointed = p.pointed.filter(|_| p.hover.is_some());
    p.preview_at = themes.then(|| tx.clock() + PREVIEW_AFTER);
}

/// The Look as it stands, at once, in both windows.
fn preview_none<H: Host>(s: &mut H) {
    s.palette_mut().preview_at = None;
    s.show_preview(None);
}

/// The window's poll, at `now`: once it's time, both windows show what the choice under the pointer, or else the
/// highlighted one, would leave the Look as, nothing kept. Whether they do since this poll.
pub fn follow<H: Host>(s: &mut H, now: f64, tx: &mut Tx) -> bool {
    let Some(due) = s.palette().preview_at else { return false };
    if now < due {
        tx.wake_after(std::time::Duration::from_secs_f64(due - now));
        return false;
    }
    s.palette_mut().preview_at = None;
    let at = match s.palette() {
        Palette { pointed: None, .. } => highlighted(s),
        Palette { hover: Some(i), .. } => *i,
        // The pointer has left the row it waited on, and no key was pressed since.
        _ => return false,
    };
    s.show_preview(listed(s).get(at).and_then(|e| candidate(s, e)).as_ref());
    true
}

/// The pointer came onto the `i`-th entry listed (`on`), or left it, also as the list moves under it: noted only.
pub fn hover<H: Host>(s: &mut H, i: usize, on: bool) {
    let p = s.palette_mut();
    p.hover = if on { Some(i) } else { p.hover.filter(|h| *h != i) };
}

/// The pointer itself moved, over the `i`-th entry listed: that choice is the one to preview, if it wasn't yet.
pub fn point<H: Host>(s: &mut H, i: usize, tx: &mut Tx) {
    let p = s.palette_mut();
    if (p.pointed, p.hover) == (Some(i), Some(i)) {
        return tx.live_only();
    }
    (p.pointed, p.hover) = (Some(i), Some(i));
    preview_later(s, tx);
}

/// The text changed: the highlight is on the first match again, the one to preview unless the pointer has moved
/// over the list: then the row under it now is.
pub fn edited<H: Host>(s: &mut H, tx: &mut Tx) {
    preview_later(s, tx);
}

/// ↑: the highlight up one, the first going to the last.
pub fn up<H: Host>(s: &mut H, tx: &mut Tx) {
    arrow(s, tx, |n| Event::Up { n });
}

/// ↓: the highlight down one, the last going to the first.
pub fn down<H: Host>(s: &mut H, tx: &mut Tx) {
    arrow(s, tx, |n| Event::Down { n });
}

/// How an entry is picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    /// Return: it runs, and the palette closes.
    Return,
    /// ⇧Return: what runs without leaving the palette (an action, a flip, a choice) runs and leaves
    /// it open, its field empty, at the top level; any other entry as [`Pick::Return`].
    Keep,
}

/// Return: picks the highlighted entry ([`pick_entry`]). With nothing listed, nothing. It's the
/// entry highlighted that is picked, found by identity ([`highlighted`]), never whatever the
/// position now holds.
pub fn run<H: Host>(s: &mut H, tx: &mut Tx) {
    pick_highlighted(s, Pick::Return, tx);
}

/// ⇧Return: runs the highlighted entry and keeps the palette open for the next, its field empty and
/// the list back at the top level, Recent first. An entry that opens something (Rename…, a place, a
/// setting's choices or the themes in Settings) leaves the palette as Return does.
pub fn run_and_stay<H: Host>(s: &mut H, tx: &mut Tx) {
    pick_highlighted(s, Pick::Keep, tx);
}

fn pick_highlighted<H: Host>(s: &mut H, pick: Pick, tx: &mut Tx) {
    let at = highlighted(s);
    let Some(entry) = listed(s).into_iter().nth(at) else { return };
    pick_entry(s, entry, pick, tx);
}

/// The palette is done with a pick: closed, or, for [`Pick::Keep`], open again with its field empty
/// and the list at the top level.
fn done<H: Host>(s: &mut H, pick: Pick, tx: &mut Tx) {
    if pick == Pick::Keep {
        let p = s.palette_mut();
        p.sub = None;
        (p.hover, p.pointed) = (None, None);
        preview_none(s);
        s.opened();
        let p = s.palette_mut();
        p.query = TextEdit::new("");
        p.query.focused = true;
        p.state = State::Open { at: 0 };
        p.seen = String::new();
        let first = listed(s).first().map(Entry::pin);
        s.palette_mut().on = first;
        tx.scroll_into_view(row_key(0));
    } else {
        dismiss(s, tx);
    }
}

/// What picking `entry` does: the same in every window ([`Host`] says how it's done there).
fn pick_entry<H: Host>(s: &mut H, entry: Entry, pick: Pick, tx: &mut Tx) {
    match entry.kind.clone() {
        // Move to… is a second step, whose rows are the folders.
        Kind::Action(Command::Torrents(OnTorrents::MoveTo)) => enter(s, SettingRef::MoveTo(None), "Move to".to_owned(), tx),
        Kind::On(OnTorrents::MoveTo, id) => {
            let title = client::display::moving::move_picker(&entry.triggers.into_iter().next().unwrap_or_default());
            enter(s, SettingRef::MoveTo(Some(id)), title, tx)
        }
        Kind::Folder(to) => {
            let on = s.palette().sub.as_ref().and_then(|sub| if let SettingRef::MoveTo(on) = sub.of { on } else { None });
            dismiss(s, tx);
            s.run_command(Command::Torrents(OnTorrents::MoveTo), on, to, tx);
        }
        Kind::Action(_) | Kind::On(..) => {
            let (command, on) = match entry.kind {
                Kind::On(c, id) => (Command::Torrents(c), Some(id)),
                Kind::Action(command) => (command, None),
                _ => return,
            };
            // One that asks for more (its name ends with "…") opens its flow: the palette leaves.
            if command.spec().name.ends_with('…') {
                dismiss(s, tx);
            } else {
                done(s, pick, tx);
            }
            s.run_command(command, on, None, tx);
        }
        Kind::Place(place) => {
            s.palette_mut().remember(&entry.kind);
            dismiss(s, tx);
            s.open_place(place, tx);
        }
        Kind::EditSaved(ref name) => {
            let name = name.clone();
            s.palette_mut().remember(&entry.kind);
            dismiss(s, tx);
            s.edit_saved(name);
        }
        Kind::Setting(of) => {
            s.palette_mut().remember(&entry.kind);
            match of {
                // The service's settings listed are the on and off ones: flipped at once.
                SettingRef::Service(key) => {
                    done(s, pick, tx);
                    flip(s, key, &entry.label);
                }
                SettingRef::Themes | SettingRef::MoveTo(_) | SettingRef::SortBy => s.choose_step(of, entry.label, tx),
            }
        }
        Kind::Choice(of, id) => {
            done(s, pick, tx);
            choose(s, of, id);
        }
        Kind::Apply(name, half) => {
            done(s, pick, tx);
            s.apply_theme(name, half);
            s.tell(client::display::settings::theme_applied().to_owned(), &entry.label);
        }
        Kind::Show => {
            dismiss(s, tx);
            s.show_themes(tx);
        }
    }
}

/// A click on the `i`-th entry listed: picks it.
pub fn pick<H: Host>(s: &mut H, i: usize, tx: &mut Tx) {
    let list = listed(s);
    let p = s.palette_mut();
    p.seen = p.query.text.clone();
    p.state = State::Open { at: i };
    p.on = list.get(i).map(Entry::pin);
    run(s, tx);
}

/// [`Host::choose_step`]'s own, for a window that does it in itself.
pub fn choose_step<H: Host>(s: &mut H, of: SettingRef, name: String, tx: &mut Tx) {
    enter(s, of, name, tx);
}

/// The palette lists the choices of the setting `of`, named `name`, in place of everything else;
/// the highlight is on the current one.
fn enter<H: Host>(s: &mut H, of: SettingRef, name: String, tx: &mut Tx) {
    let p = s.palette_mut();
    let before = std::mem::take(&mut p.query.text);
    p.query = TextEdit::new("");
    p.query.focused = true;
    p.sub = Some(Sub { of, name: name.clone(), before });
    let list = listed(s);
    let at = list.iter().position(|e| e.selected).unwrap_or(0);
    let p = s.palette_mut();
    p.state = State::Open { at };
    p.seen = String::new();
    p.on = list.get(at).map(Entry::pin);
    let n = s.palette().sub.as_ref().map_or(0, |sub| choices_count(s, sub));
    tx.announce(client::display::app::choices_of(&name, n), rune::LiveRegion::Polite);
    tx.scroll_into_view(row_key(at));
    let p = s.palette_mut();
    (p.hover, p.pointed) = (None, None);
    preview_none(s);
}

/// Flips an on or off setting, and tells so.
fn flip<H: Host>(s: &mut H, key: &str, name: &str) {
    let Some(Control::Switch(switch)) = st::service_setting(key).map(|setting| setting.control) else { return };
    s.flip_switch(switch, name);
}

/// Sets the choice `id` of a setting: the column Sort by… sorts by.
fn choose<H: Host>(s: &mut H, of: SettingRef, id: &'static str) {
    if of == SettingRef::SortBy {
        s.sort_by_column(id);
    }
}

/// The key of the `i`-th command's row, as the palette draws it.
pub fn row_key(i: usize) -> String {
    format!("palette-row-{i}")
}

/// Sort by…, run as a command: the main window's palette at its columns.
pub fn sort_by(s: &mut Phantom, tx: &mut Tx) {
    if !s.palette.is_open() {
        open(s);
    }
    enter(s, SettingRef::SortBy, client::display::app::sort_by().to_owned(), tx);
}

// ---- The main window ----

impl Host for Phantom {
    fn palette(&self) -> &Palette {
        &self.palette
    }

    fn palette_mut(&mut self) -> &mut Palette {
        &mut self.palette
    }

    fn shown(&self) -> bool {
        true
    }

    fn context(&self) -> Context<'_> {
        Context::main(self, Focus::List)
    }

    fn commands(&self) -> Vec<Entry> {
        offered(self)
    }

    fn service_settings(&self) -> Option<&Settings> {
        self.service_settings.as_ref()
    }

    fn saved_themes(&self) -> Vec<SavedTheme> {
        self.palette.saved.clone()
    }

    fn editing(&self) -> (Target, Theme) {
        (Target::Active, self.looks.borrow().theme().clone())
    }

    fn heading_of(&self, group: Group) -> String {
        main_heading(self, group)
    }

    fn show_preview(&self, shown: Option<&Theme>) {
        self.looks.borrow_mut().preview(shown);
    }

    /// Opens over whatever else was open; looks at the disk for Open and Reveal, of the torrent and
    /// of the file.
    fn opening(&mut self) {
        crate::overlay::opening(self, crate::overlay::Overlay::Palette);
        look_at_disk(self);
        look_at_file(self);
        // One palette at a time: it previews in both windows.
        self.settings.post(|w, _| {
            if w.palette().is_open() {
                close(w);
            }
        });
    }

    /// Asks Settings for the saved themes and the service for its settings.
    fn opened(&mut self) {
        self.settings.post(|w, _| {
            let saved = w.saved.list().to_vec();
            w.main.post(move |m, _| m.palette.saved = saved);
        });
        self.service.settings(Box::new(|s: &mut Phantom, result, _| {
            if let Ok(settings) = result {
                s.service_settings = Some(settings);
            }
        }));
    }

    fn triggered(&self, query: &str) -> Triggered {
        torrents_triggered(self, query)
    }

    fn run_command(&mut self, command: Command, on: Option<TorrentId>, to: Option<proto::AbsolutePath>, tx: &mut Tx) {
        // Another torrent than the selection's: the list's selection stays as it is (the user, 2026-12-29).
        let ids = on.map_or_else(|| super::selection(self), |id| vec![id]);
        if let Some(to) = to {
            return super::moving::start(self, ids, to);
        }
        match command {
            // The look at the disk as the palette opened was only at the selection's.
            Command::Torrents(OnTorrents::Open) if on.is_some() => super::opening::ask_torrents(self, &ids, Show::Open),
            Command::Torrents(OnTorrents::Reveal) if on.is_some() => super::opening::ask_torrents(self, &ids, Show::Reveal),
            Command::Torrents(c) => crate::commands::run_on_torrents(self, c, &ids, tx),
            Command::App(c) => crate::commands::run_in_app(self, c, tx),
            Command::Files(c) => c.run(self, tx),
            Command::Sheet(_) => unreachable!("the main window has no sheet"),
        }
    }

    fn open_place(&mut self, place: Place, _: &mut Tx) {
        self.settings.post(move |w, tx| {
            st::open(w);
            match place {
                Place::Settings => {}
                Place::Tab(tab) => st::show_tab(w, tab),
                Place::EditTheme => {
                    st::show_tab(w, Tab::Appearance);
                    st::themes::edit_active(w);
                }
                Place::AppIcon => st::show_icons(w, tx),
            }
        });
    }

    fn edit_saved(&mut self, name: Name) {
        self.settings.post(move |w, _| {
            st::open(w);
            st::show_tab(w, Tab::Appearance);
            st::themes::edit_named(w, &name);
        });
    }

    fn show_themes(&mut self, _: &mut Tx) {
        self.settings.post(st::show_themes);
    }

    fn flip_switch(&mut self, switch: Switch, name: &str) {
        let Some(on) = self.service_settings.as_ref().map(|settings| switch.stored(settings)) else { return };
        let words = format!("{name}: {}", on_off(!on));
        super::send_setting(self, switch.set(!on), move |s| s.tell(words, ""));
    }

    fn apply_theme(&mut self, name: Name, half: Option<Appearance>) {
        self.settings.post(move |w, _| st::themes::apply_named(w, &name, half));
    }

    /// The status bar tells what was changed, with Undo, which is ⌘Z's too.
    fn tell(&mut self, words: String, names: &str) {
        use std::rc::Rc;

        use crate::notice::{Notice, NoticeAction};
        let mut undo = NoticeAction::new(client::display::app::undo(), crate::changes::press);
        undo.hint = Some(Rc::new(|_: &Phantom| Some(crate::shortcuts::hint(InApp::Undo))));
        undo.undo = true;
        let notice = Notice::new(words).long().with_actions(vec![undo]);
        self.bar.tell(if names.is_empty() { notice } else { notice.with_names(names) });
    }

    fn undo(&mut self) {
        crate::changes::press(self);
    }

    fn move_folders(&self) -> Vec<(String, proto::AbsolutePath, bool)> {
        let folders = super::recent::offered(self);
        let names = super::recent::names(&folders);
        folders.into_iter().zip(names).map(|(f, name)| (name, f.folder, f.default)).collect()
    }

    fn sort_columns(&self) -> Vec<(&'static str, String, bool)> {
        let sorted = self.table.sort().map(|(c, _)| c.to_owned());
        super::layout::Column::ALL.into_iter().map(|c| (c.id(), c.title().to_owned(), sorted.as_deref() == Some(c.id()))).collect()
    }

    fn sort_by_column(&mut self, id: &'static str) {
        if let Some(c) = super::layout::Column::from_id(id) {
            super::sort_by(self, c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use machine::every;
    use machine::{Row, table};

    every!(State {
        State::Closed => [State::Closed],
        State::Open { .. } => [State::Open { at: 0 }, State::Open { at: 2 }],
    });

    every!(Event {
        Event::Open => [Event::Open],
        Event::Up { .. } => [Event::Up { n: 0 }, Event::Up { n: 1 }, Event::Up { n: 3 }, Event::Up { n: 5 }],
        Event::Down { .. } => [Event::Down { n: 0 }, Event::Down { n: 1 }, Event::Down { n: 3 }, Event::Down { n: 5 }],
        Event::Close => [Event::Close],
    });

    /// Every state × event pair, by the module's table.
    #[test]
    fn every_pair_is_decided() {
        let rows: Vec<Row<State, Event, State>> = vec![
            Row { says: "opening highlights the first", when: |_, e| *e == Event::Open, then: |_, _, out| *out == State::Open { at: 0 } },
            Row { says: "closing closes", when: |_, e| *e == Event::Close, then: |_, _, out| *out == State::Closed },
            Row {
                says: "an arrow while closed does nothing",
                when: |s, e| *s == State::Closed && matches!(e, Event::Up { .. } | Event::Down { .. }),
                then: |_, _, out| *out == State::Closed,
            },
            Row {
                says: "↑ moves up one, the first going to the last",
                when: |s, e| matches!(s, State::Open { .. }) && matches!(e, Event::Up { .. }),
                then: |s, e, out| match (s, e, out) {
                    (State::Open { at }, Event::Up { n }, State::Open { at: to }) => *to == if *n == 0 { 0 } else { (at + n - 1) % n },
                    _ => false,
                },
            },
            Row {
                says: "↓ moves down one, the last going to the first",
                when: |s, e| matches!(s, State::Open { .. }) && matches!(e, Event::Down { .. }),
                then: |s, e, out| match (s, e, out) {
                    (State::Open { at }, Event::Down { n }, State::Open { at: to }) => *to == if *n == 0 { 0 } else { (at + 1) % n },
                    _ => false,
                },
            },
        ];
        table(|s: &State, e: &Event| decide(*s, *e), &rows, &[]);
    }

    /// The letters in order match, any case; a prefix and word starts rank first.
    #[test]
    fn a_query_matches_its_letters_in_order_and_ranks_word_starts_first() {
        assert_eq!(score("", "Rename…"), Some(0));
        assert!(score("ren", "Rename…").is_some());
        assert!(score("REN", "Rename…").is_some());
        assert!(score("rnm", "Rename…").is_some());
        assert_eq!(score("nre", "Rename…"), None);
        assert_eq!(score("ren", "Resume"), None);
        assert!(score("ren", "Rename…") > score("ren", "Remove (keep files)"));
        assert!(score("mt", "Move to…") > score("mt", "Copy magnet link"));
        assert!(score("del", "Delete (files to the Trash)") > score("del", "Cancel move"));
    }

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    /// An adjacent swap is one edit, as an insertion, a deletion and a substitution are.
    #[test]
    fn the_distance_counts_a_swap_as_one_edit() {
        let d = |a: &str, b: &str| distance(&chars(a), &chars(b));
        assert_eq!(d("pause", "pause"), 0);
        assert_eq!(d("pasue", "pause"), 1, "a swap");
        assert_eq!(d("paus", "pause"), 1, "an insertion");
        assert_eq!(d("pauuse", "pause"), 1, "a deletion");
        assert_eq!(d("pouse", "pause"), 1, "a substitution");
        assert_eq!(d("", "abc"), 3);
        assert_eq!(d("ab", "ba"), 1);
        assert_eq!(d("abc", "bca"), 2);
        assert_eq!(d("kitten", "sitting"), 3);
    }

    /// Under 4 letters no typo is forgiven, 4 to 7 one edit, 8 or more two; of the whole word or of
    /// its start as long as the query word.
    #[test]
    fn a_typo_is_forgiven_by_the_length_of_the_word() {
        assert!(!typo("stp", "stop"), "3 letters: none");
        assert!(typo("stpo", "stop"));
        assert!(typo("pasue", "pause"));
        assert!(typo("verfy", "verify"), "the whole word is closer");
        assert!(typo("verfi", "verify"), "half typed, with a swap: verif");
        assert!(!typo("vrif", "verify"), "two edits from its start");
        assert!(!typo("xxxxx", "pause"));
        assert!(!typo("abcdef", "abxxef"), "two edits at 6 letters");
        assert!(typo("abcdefgh", "abxdefxh"), "two edits at 8 letters");
    }

    /// Each query word must match something; a name ranks over a keyword, a whole word over a
    /// prefix, and a typo over nothing but under every real match.
    #[test]
    fn a_query_matches_by_words_and_ranks_names_over_keywords_and_typos() {
        let delete = |q: &str| matching(q, "Delete", &["erase", "remove", "trash"], "torrent torrents");
        let remove = |q: &str| matching(q, "Remove (keep files)", &["forget", "delete"], "torrent torrents");
        assert!(remove("remove") > delete("remove"), "a name over a keyword");
        assert!(delete("delete") > remove("delete"));
        assert!(delete("remove").is_some() && remove("delete").is_some());
        assert!(delete("rem").is_some(), "a prefix of a keyword");
        assert_eq!(delete("emo"), None, "never scattered letters of a keyword");
        assert!(delete("erase") > delete("eras"), "a whole word over a prefix");
        assert!(delete("delete torrent").is_some(), "the name, then the section");
        assert_eq!(delete("delete zzz"), None, "a word that matches nothing leaves it out");
        assert!(delete("torrent").is_some(), "the section");
        assert!(delete("delete") > delete("erase"), "more of the name first");
        let typed = matched("delte", "Delete", &[], "", None);
        assert_eq!(typed.map(|(_, typo)| typo), Some(false), "delte is still its letters in order");
        let (pause, kws) = ("Pause", &["stop", "halt"][..]);
        let exact = matched("pause", pause, kws, "", None).unwrap();
        let typo_only = matched("pasue", pause, kws, "", None).unwrap();
        assert!(!exact.1 && typo_only.1, "only the second is a typo");
        assert!(exact.0 > typo_only.0, "an exact match over a typo");
        let kw_exact = matched("stop", pause, kws, "", None).unwrap().0;
        let kw_prefix = matched("sto", pause, kws, "", None).unwrap().0;
        assert!(kw_exact > kw_prefix && kw_prefix > typo_only.0);
        assert!(matched("stpo", pause, kws, "", None).is_some_and(|(_, typo)| typo), "a swap in a keyword");
        assert_eq!(matched("stp", pause, kws, "", None), None, "3 letters: no typo");
        assert!(matched("pasue", "Pause", &[], "", None).unwrap().0 < matched("pa", "Pause", &[], "", None).unwrap().0);
    }

    /// An entry with triggers: some word has to be in it, whatever else the words match, each still matching
    /// something; so nothing typed, or nothing of its triggers, leaves the entry out. A word is in it whole, then by
    /// its start, then inside a word, and never by scattered letters or a typo.
    #[test]
    fn an_entry_with_triggers_is_found_only_by_a_word_in_one() {
        let boil = |query: &str, word: &str| {
            let hit = trigger_match(query, &[word])?;
            matched(query, "Boil water", &["heat"], "kitchen", Some(&hit))
        };
        for left_out in ["", " ", "boil", "heat", "kitchen boil", "boil rd", "boil kettel", "red zzz"] {
            assert_eq!(boil(left_out, "Red kettle"), None, "{left_out:?}");
        }
        for found in ["red", "RED", "ett", "boil red", "red boil", "heat ket", "kitchen red", "red kettle", "b k"] {
            assert!(boil(found, "Red kettle").is_some_and(|(_, typo)| !typo), "{found:?}");
        }
        assert!(boil("biol kettle", "Red kettle").is_some_and(|(_, typo)| typo), "the name's own typo is one still");
        assert!(boil("boil red", "Red") > boil("boil red", "Redder") && boil("boil red", "Redder") > boil("boil red", "Bored"));
        assert_eq!(boil("boil red", "Red"), boil("boil red", "The red one"), "the word's length says nothing");
        let (short, long) = (trigger_match("red", &["Red"]), trigger_match("red", &["Red"]));
        assert_eq!(matched("red", "Boil", &[], "", short.as_ref()), matched("red", "Boil the water", &[], "", long.as_ref()));
        assert_eq!(trigger_match("été", &["L'ÉTÉ"]), trigger_match("ete", &["l'ete"]), "any case, any letters");
        assert!(
            trigger_match("off", &["Priority: Off", "skip"]) == trigger_match("skip", &["Priority: Off", "skip"]),
            "by the trigger it's best in"
        );
    }

    /// Within a name match: letters on word starts, then runs, then the name of fewer words; a name over a
    /// keyword.
    #[test]
    fn a_name_match_ranks_by_word_starts_then_runs_then_words() {
        let rank = |q: &str, name: &str| matching(q, name, &[], "").unwrap();
        assert!(rank("cml", "Copy magnet link") > rank("cml", "Copy a magnet at the end of link"), "fewer words");
        assert_eq!(rank("pr", "Priority: Normal"), rank("pr", "Priority: Off"), "letters don't count");
        assert!(rank("mt", "Move to…") > rank("mt", "Copy magnet link"), "word starts");
        assert!(rank("rem", "Remove") > rank("rem", "Rexemx"), "a run over scattered letters");
        assert!(rank("ab", "Ab") > rank("ab", "Abc"));
        assert_eq!(matching("opy", "Copy magnet link", &[], ""), None);
        assert!(
            matching("seed", "Stop seeding", &[], "") > matching("seed", "Sheet and dialog", &[], ""),
            "a word's start over letters inside words"
        );
        assert!(name_score("abc", "a abc") > name_score("abc", "axbxc"), "a run at a word start over scattered letters");
        assert!(anchored("cml", "Copy magnet link") && anchored("comli", "Copy magnet link") && anchored("sto", "Stop seeding"));
        assert!(!anchored("start", "Stop seeding at ratio") && !anchored("seed", "Sheet and dialog"), "letters inside words");
        let start = |name: &str, keywords: &[&str]| matching("start", name, keywords, "").unwrap();
        assert!(start("Resume", &["start"]) > start("Stop seeding at ratio", &[]), "a keyword over scattered letters");
        assert!(
            start("Stop seeding at ratio", &[]) > matched("strat", "Resume", &["start"], "", None).unwrap().0,
            "scattered letters over a typo"
        );
        assert!(matching("sto", "Pause", &["stop"], "").unwrap() > matching("sto", "Pause", &["stopper"], "").unwrap() - 1);
        assert!(matching("stop", "Pause", &["stop"], "") > matching("sto", "Pause", &["stop"], ""), "an exact keyword over a prefix");
        assert!(matching("cp", "Copy magnet link", &[], "").is_some());
        assert!(matching("x", "Pause", &["x-ray"], "").is_some(), "a keyword by its start");
        assert!(rank("pause", "Pause") > matching("pause", "Resume", &["pause"], "").unwrap(), "a name over a keyword");
    }
}
