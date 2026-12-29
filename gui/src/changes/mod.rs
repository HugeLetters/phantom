//! Undo (#221, #255): ⌘Z, in the main window or in Settings, takes back the newest change, whoever
//! made it, the app or another client: a torrent action (Remove, Delete, Move to Trash) or a
//! settings change (Return in a field, a switch, a folder, an App icon, a style setting, or a pick
//! from, or a change of, the saved themes), one per
//! step. [`machine`] keeps the order and says which change ⌘Z takes; this carries it out. An app
//! setting's change (the App icon, a style setting, in `gui.json`) the app undoes itself, from what
//! it was before, kept here in memory; a service setting's it asks the service to undo, which keeps
//! its own changes and never the app's; a torrent action's it asks the service to undo, which keeps
//! its undo stack. A setting's undo opens Settings at its tab, focuses its control, and tells what it
//! went back to ("Port is back to 6881"); one that fails says "Couldn't undo the change": with Try
//! again while the service still has the change, else it's gone.
//! A torrent action's undo brings it back in the list, behind Settings if it's open, and tells
//! what came back. The list is the main window's; ⌘Z in Settings is posted to it, and what an undo
//! shows in Settings is posted there ([`crate::windows`]). Edit ▸ Undo names the change it would take ([`menu_title`]). No redo; quitting
//! the app forgets its settings changes (the service keeps the torrents' stack).

pub mod machine;
pub mod session;

use std::collections::BTreeMap;

use client::{Failure, display};
use proto::{Configured, Refusal, ServiceError, SettingName, SettingUndone};
use rune::Tx;

use crate::model::settings::{self, Side};
use crate::model::{Phantom, retry};
use crate::notice::Notice;
use crate::platform::app_icon::Icons;
use crate::style::saved::{Name, Saved, SavedTheme};
use crate::style::theme::{Appearance, Looks, Theme};
use crate::windows::Which;
use machine::{AppSetting, Command, Do, Entry, Event, Observed, Of};
use session::{Session, Sheet};

/// The app's side of the settings changes.
pub struct Changes {
    pub state: machine::State,
    /// What each app setting's change was before, by its id.
    was: BTreeMap<u64, Was>,
    /// The next id for a change the app makes: of its own setting, or sent to the service.
    next: u64,
    /// Each service setting's value as the app saw it before it last changed, and now, as an undo
    /// words them: what an undo tells it undid. The stream may bring the undone value back before
    /// the undo's own answer does, so the one before is kept too.
    seen: BTreeMap<proto::SettingName, (Option<String>, String)>,
    /// While a sheet over Settings that edits things is open: its steps ([`session`]).
    session: Option<Session>,
}

/// What an app setting was before a change.
#[derive(Clone)]
pub enum Was {
    /// The App icon as it was: before a pick, or when its sheet opened. With what Edit ▸ Undo
    /// says of it, "App icon: Dark Hour → Memento Mori".
    Icon(Option<Icons>, String),
    /// The style setting `key`, worded `label`, set on `side` of the current theme or a saved theme
    /// (`Target`): the themes as they were.
    Style { key: &'static str, label: &'static str, was: Themes, target: Target, side: Side },
    /// The themes as they were before a change of the saved ones, or an Apply.
    Themes(Themes, ThemeChange),
    /// The themes as they were when the editor of `Target` opened: what its Done kept.
    Edit(Themes, Target),
    /// The App icon's colors as they were: before a pick in Customize, or when it opened.
    Tints(crate::style::icon::IconSettings),
}

impl Was {
    /// The app setting this is the `was` of, as the machine lists it.
    pub fn kind(&self) -> AppSetting {
        match self {
            Was::Icon(..) => AppSetting::Icon,
            Was::Style { .. } => AppSetting::Style,
            Was::Themes(..) => AppSetting::Themes,
            Was::Edit(..) => AppSetting::Edit,
            Was::Tints(..) => AppSetting::Tints,
        }
    }

    /// What Edit ▸ Undo says of undoing this change.
    fn menu_title(&self) -> String {
        match self {
            Was::Themes(_, change) => display::undo::undo_named(&change.words()),
            Was::Edit(_, target) => display::undo::undo_named(&edit_words(target)),
            // A saved theme's: named with it, "Undo Tone of Evening".
            Was::Style { label, target: Target::Saved(name), .. } => {
                display::undo::undo_named(&display::settings::of_theme(label, name.as_str()))
            }
            Was::Style { label, .. } => display::undo::undo_change(label),
            Was::Icon(_, words) => display::undo::undo_named(words),
            Was::Tints(..) => display::undo::undo_change(display::settings::setting_short("app_icon_settings")),
        }
    }
}

/// The current theme and the saved ones: what an undo of a change of them puts back whole.
/// Undo takes changes newest first, so they're as the change left them when it's undone.
#[derive(Clone, Debug, PartialEq)]
pub struct Themes {
    pub active: Theme,
    pub saved: Vec<SavedTheme>,
}

impl Themes {
    pub fn of(looks: &Looks, saved: &Saved) -> Themes {
        Themes { active: looks.theme().clone(), saved: saved.list().to_vec() }
    }

    /// The theme `target` names, if there's one.
    pub fn get(&self, target: &Target) -> Option<&Theme> {
        match target {
            Target::Active => Some(&self.active),
            Target::Saved(name) => self.saved.iter().find(|s| s.name == *name).map(|s| &s.theme),
        }
    }
}

/// The theme a style setting's change is of: the current theme, or a saved one by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Active,
    Saved(Name),
}

/// A change of the themes: an Apply of a saved one into the current theme, or a change of the
/// saved ones.
#[derive(Clone, Debug, PartialEq)]
pub struct ThemeChange {
    pub verb: ThemeVerb,
    /// The saved theme it's of.
    pub name: Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeVerb {
    /// Into the current theme: both halves, or one.
    Apply(Option<Appearance>),
    /// The current theme saved under a new name.
    Save,
    /// The current theme saved over the saved one of its name.
    Replace,
    Delete,
}

impl ThemeChange {
    /// What Edit ▸ Undo and the undo's notice name it by: "Apply Evening's Dark".
    pub fn words(&self) -> String {
        let (verb, half) = match self.verb {
            ThemeVerb::Apply(half) => ("Apply", half.map(Appearance::label)),
            ThemeVerb::Save => ("Save", None),
            ThemeVerb::Replace => ("Replace", None),
            ThemeVerb::Delete => ("Delete", None),
        };
        display::settings::theme_change(verb, self.name.as_str(), half)
    }
}

/// What Edit ▸ Undo and the undo's notice name an editor's Done by: "Edit of Night", "Edit of
/// the current theme".
pub fn edit_words(target: &Target) -> String {
    match target {
        Target::Active => display::settings::of_theme("Edit", "the current theme"),
        Target::Saved(name) => display::settings::of_theme("Edit", name.as_str()),
    }
}

impl Default for Changes {
    fn default() -> Self {
        // From now in nanoseconds, so an id is never one an earlier run of the app gave a change
        // the service still lists.
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        Self { state: machine::State::default(), was: BTreeMap::new(), next: now, seen: BTreeMap::new(), session: None }
    }
}

impl Changes {
    /// Takes `settings` as the service's now.
    fn see(&mut self, settings: &proto::Settings) {
        for name in proto::SettingName::ALL {
            let value = display::settings::setting_value(name, settings);
            match self.seen.get_mut(&name) {
                Some((before, now)) if *now != value => *before = Some(std::mem::replace(now, value)),
                Some(_) => {}
                None => {
                    self.seen.insert(name, (None, value));
                }
            }
        }
    }

    /// What `name` was before the undo that answered with `after`: what the app had, or, if the
    /// stream already brought the undone value back, the one before it.
    fn undone_value(&mut self, name: proto::SettingName, after: &proto::Settings) -> String {
        let now = display::settings::setting_value(name, after);
        let undone = match self.seen.get(&name) {
            Some((before, seen)) if *seen == now => before.clone(),
            Some((_, seen)) => Some(seen.clone()),
            None => None,
        };
        self.see(after);
        undone.unwrap_or(now)
    }

    fn decide(&mut self, event: Event) -> Result<(), machine::Nothing> {
        self.state = machine::decide(&self.state, &event)?;
        Ok(())
    }

    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// What an app setting's `change` was before it.
    fn was_of(&self, change: &machine::Change) -> Option<&Was> {
        match change {
            machine::Change::App { id, .. } => self.was.get(id),
            machine::Change::Sent { .. }
            | machine::Change::Listed { .. }
            | machine::Change::Action { .. }
            | machine::Change::Pending { .. } => None,
        }
    }
}

/// An app setting changed; it was `was`.
pub fn app_changed(s: &mut Phantom, was: Was) {
    let c = &mut s.changes;
    let id = c.id();
    let of = was.kind();
    c.was.insert(id, was);
    match &mut c.session {
        Some(session) if session.owns(&of) => {
            session.push(id);
            let _ = c.decide(Event::Command(Command::Edited { id, of }));
        }
        _ => {
            let _ = c.decide(Event::Command(Command::Changed { id, of }));
        }
    }
    // Past the last 20, an app change's `was` goes with it.
    c.was.retain(|id, _| c.state.list.iter().any(|ch| matches!(ch, machine::Change::App { id: i, .. } if i == id)));
}

/// A change of the service setting `name` is being sent: the id it's sent by.
pub fn sent(s: &mut Phantom, name: SettingName) -> u64 {
    let by = s.changes.id();
    let _ = s.changes.decide(Event::Command(Command::Sent { by, name }));
    by
}

/// The answer to the change sent `by` came: the change it made, if it made one (refused, or the
/// value was already that, none).
pub fn answered(s: &mut Phantom, by: u64, set: Option<&proto::SettingSet>) {
    let (seq, at) = set.map_or((None, 0), |set| (set.change.as_ref().map(|c| c.seq), set.at));
    let _ = s.changes.decide(Event::Observed(Observed::Answered { by, seq, at }));
    run(s);
}

/// The settings a snapshot carries: newer than the app has (the machine says), they're its
/// settings, shown at once.
pub fn observe(s: &mut Phantom, configured: Configured) {
    let before = s.changes.state.at;
    let _ = s.changes.decide(Event::Observed(Observed::Listed { at: configured.at, changes: configured.changes }));
    if s.changes.state.at != before {
        let settings = configured.settings;
        s.service_settings = Some(settings.clone());
        s.changes.see(&settings);
        s.settings.post(move |w, _| {
            if let Some(sheet) = &mut w.sheet {
                sheet.observe(settings);
            }
        });
    }
    run(s);
}

/// The service's undo stack, as a snapshot newer than any the app took lists it (`at`, its epoch
/// and version): the torrent actions ⌘Z takes join the list as the app learns of them.
pub fn observe_stack(s: &mut Phantom, at: (u64, u64), stack: &[proto::Undoable]) {
    let entries = stack.iter().map(|u| Entry { seq: u.seq, torrents: u.torrents.iter().map(|t| t.id).collect() }).collect();
    let _ = s.changes.decide(Event::Observed(Observed::Stack { at, entries }));
    run(s);
}

/// A Remove, Delete or Move to Trash of `torrents` is being sent, the newest entry on the stack
/// the app knows being `after`: it's the newest change from now, before any snapshot lists it.
/// The id it's sent as, for [`made`].
pub fn acted(s: &mut Phantom, after: u64, torrents: Vec<u64>) -> u64 {
    let id = s.changes.id();
    let _ = s.changes.decide(Event::Command(Command::Acted { id, after, torrents }));
    id
}

/// The answer to the torrent action sent as `id` came: the entry it made on the stack, if any.
pub fn made(s: &mut Phantom, id: u64, seq: Option<u64>) {
    let _ = s.changes.decide(Event::Observed(Observed::Made { id, seq }));
    run(s);
}

/// ⌘Z, in the main window or in Settings: the newest change, whoever made it; with none, nothing.
/// While a sheet is open, the newest of its own steps, and only those ([`session`]): what came
/// before it stays until it's closed.
pub fn press(s: &mut Phantom) {
    let event = match &s.changes.session {
        Some(session) => match session.top(&s.changes.state) {
            Some(id) => Command::PressApp { id },
            None => return,
        },
        None => Command::Press,
    };
    if s.changes.decide(Event::Command(event)).is_ok() {
        run(s);
    }
}

/// A sheet opened, the `id`th in Settings: its steps are its own from now on, until it closes.
pub fn sheet_opened(s: &mut Phantom, sheet: Sheet, id: u64) {
    s.changes.session = Some(Session::new(sheet, id));
}

/// A sheet over Settings that edits things ended, as Settings settled it at once
/// ([`session`]): its steps leave the list, and `into`, if any (Done's, if it changed anything),
/// is the one step they become.
pub fn sheet_closed(s: &mut Phantom, into: Option<Was>) {
    let session = s.changes.session.take();
    fold(&mut s.changes, session, into);
}

/// The sheet's session ends at once, its steps gone and none folded: its theme is gone.
pub fn sheet_dropped(s: &mut Phantom) {
    let session = s.changes.session.take();
    fold(&mut s.changes, session, None);
}

fn fold(c: &mut Changes, session: Option<Session>, into: Option<Was>) {
    let ids = session.map(Session::into_ids).unwrap_or_default();
    let into = into.map(|was| {
        let id = c.id();
        let of = was.kind();
        c.was.insert(id, was);
        (id, of)
    });
    for id in &ids {
        c.was.remove(id);
    }
    let _ = c.decide(Event::Command(Command::Fold { ids, into }));
    c.was.retain(|id, _| c.state.list.iter().any(|ch| matches!(ch, machine::Change::App { id: i, .. } if i == id)));
}

/// The Undo in the notice of the torrent action `seq`: that one, while ⌘Z hasn't taken it.
pub fn press_action(s: &mut Phantom, seq: u64) {
    if s.changes.decide(Event::Command(Command::PressAction { seq })).is_ok() {
        run(s);
    }
}

/// The Try again in the notice of a failed undo of the service setting's change `seq`: that one,
/// while it's the newest of them and ⌘Z hasn't taken it.
pub fn press_setting(s: &mut Phantom, seq: u64) {
    if s.changes.decide(Event::Command(Command::PressSetting { seq })).is_ok() {
        run(s);
    }
}

/// Whether ⌘Z has a change to take back ([`press`]), for the menu bar and the main menu.
pub fn can_undo(s: &Phantom) -> bool {
    match &s.changes.session {
        Some(session) => session.top(&s.changes.state).is_some(),
        None => s.changes.state.top().is_some(),
    }
}

/// What Edit ▸ Undo says: the change ⌘Z would take back, "Undo Port Change", "Undo Remove of
/// Album"; else "Undo", as while a field of Settings is being edited with Settings in front, whose
/// own undo ⌘Z then is.
pub fn menu_title(s: &Phantom) -> String {
    let editing = s.front == Which::Settings && s.settings_told.editing;
    let top = match &s.changes.session {
        Some(session) => session
            .top(&s.changes.state)
            .and_then(|id| s.changes.state.list.iter().find(|c| matches!(c, machine::Change::App { id: i, .. } if *i == id))),
        None => s.changes.state.top(),
    };
    let named = match top.map(machine::Change::of) {
        _ if editing => None,
        Some(Of::Action(seq)) => s.undo.iter().find(|u| u.seq == seq).map(display::undo::undo_entry),
        Some(Of::Service(name)) => Some(display::undo::undo_change(display::settings::setting_short(name.key()))),
        Some(Of::App(_)) => top.and_then(|c| s.changes.was_of(c)).map(Was::menu_title),
        // Sent, not listed yet: for a moment.
        Some(Of::Pending) | None => None,
    };
    named.unwrap_or_else(|| display::app::undo().to_owned())
}

/// Carries out what the machine says, until it says nothing.
fn run(s: &mut Phantom) {
    while let Some(todo) = machine::next(&s.changes.state) {
        match todo {
            Do::Undo { id } => {
                // The app settings are Settings', which shows them.
                if let Some(was) = s.changes.was.remove(&id) {
                    // A step of the open sheet says so: Settings drops it if that sheet has ended.
                    let sheet = s.changes.session.as_ref().and_then(|session| session.id(id));
                    s.settings.post(move |w, tx| settings::undo_app(w, was, sheet, tx));
                }
                let _ = s.changes.decide(Event::Observed(Observed::AppUndone { id }));
            }
            Do::Ask { seq } => {
                let _ = s.changes.decide(Event::Command(Command::Asked { seq }));
                s.service.undo_setting(Box::new(move |s: &mut Phantom, undone, _: &mut Tx| undid(s, seq, undone)));
            }
            Do::AskAction { seq } => {
                let _ = s.changes.decide(Event::Command(Command::AskedAction { seq }));
                crate::model::ask_undo(
                    s,
                    seq,
                    Box::new(move |s: &mut Phantom, took, _: &mut Tx| {
                        let _ = s.changes.decide(Event::Observed(Observed::ActionAnswered { asked: seq, took }));
                        run(s);
                    }),
                );
            }
        }
    }
}

/// The service's answer to the undo asked for `asked`.
fn undid(s: &mut Phantom, asked: u64, undone: Result<SettingUndone, Failure>) {
    match undone {
        Ok(SettingUndone { change, settings }) => {
            let _ = s.changes.decide(Event::Observed(Observed::Undid { asked, took: change.seq, by: change.by }));
            // From the main window too: Settings opens at it.
            let (name, shown) = (change.name, settings.clone());
            s.settings.post(move |w, tx| settings::undone(w, name, shown, tx));
            let short = display::settings::setting_short(change.name.key());
            // What was set before the undo: the settings as the app last had them.
            let now = display::settings::setting_value(change.name, &settings);
            let undone = s.changes.undone_value(change.name, &settings);
            s.bar.tell(Notice::setting_undone(short, &undone, &now));
        }
        Err(failure) => {
            // The setting it was of, as the list names it, before the entry goes.
            let of = s.changes.state.list.iter().find_map(|c| match c {
                machine::Change::Listed { seq, name, .. } if *seq == asked => Some(display::settings::setting_short(name.key()).to_owned()),
                _ => None,
            });
            // Gone: nothing there (another client undid it first, and the list follows), or the
            // torrents didn't start again after the change was saved, which the service keeps no
            // change of. Any other failure leaves the change with the service.
            let nothing = matches!(failure, Failure::Refused(Refusal::NothingToUndo));
            let gone = nothing || matches!(failure, Failure::Failed(ServiceError::NotRestarted { .. }));
            let answer = if gone { Observed::Refused { asked } } else { Observed::Failed { asked } };
            let _ = s.changes.decide(Event::Observed(answer));
            if !nothing {
                let why = display::sentence(&format!("{failure:#}"));
                let notice =
                    Notice::error(display::undo::undo_failed()).with_listing(display::notice::Listing::new(&of.unwrap_or_default(), &why));
                let again = (!gone).then(|| retry::setting_undo(asked));
                s.bar.tell(notice.with_actions(again.into_iter().collect()));
            }
        }
    }
    run(s);
}
