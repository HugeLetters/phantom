//! Every command the app offers, each declared once (#33, #486): its name, the icon a style draws
//! for it, its keys, its keywords, where it can appear at all ([`Scope`]), when it can be done there
//! (`when`) and what it does (`run`), in one [`Decl`]. The menu bar (`menu_bar`), the row menu, the
//! file menu, the command palette, the empty list's hint, the tooltips, the keys (`shortcuts`) and
//! each row's toggle ([`row_toggle`]) all read it, and each asks [`Command::offer`] whether it can
//! be done, so a name, an icon, a key or a rule can't differ between two places. The key a surface
//! shows beside a command is [`Command::hint`]'s, which has none where the key would do something else. A new command
//! is a variant and its arm in its kind's `decl`; `gui/RECIPES.md` lists the other places it touches.
//!
//! There are four kinds, each its own type, so a place offers only its own kind (the row menu holds
//! [`OnTorrents`], the file menu [`OnFiles`]):
//!
//! | Kind           | Acts on                                    | Offered by                      |
//! |----------------|--------------------------------------------|---------------------------------|
//! | [`OnTorrents`] | the selected torrents                      | the row menu, the palette, keys |
//! | [`OnFiles`]    | the selected files of the pane's torrent   | the file menu, keys in the list |
//! | [`InApp`]      | nothing selected: the app                  | the palette, the toolbar, keys  |
//! | [`OnSheet`]    | the sheet open over Settings, or its tab   | the palette, in Settings        |
//!
//! Where a command is offered is graded ([`Command::offer`], an [`Offer`]) from the [`Context`] a
//! surface is in:
//!
//! | `scope` holds | `when` holds | Offer           | Palette | Menu bar | Row and file menus  |
//! |---------------|---------------|-----------------|---------|----------|---------------------|
//! | no            |               | `Hidden`        | –       | –        | –                   |
//! | yes           | no            | `Disabled(why)` | –       | greyed*  | greyed if it [comes back](Offer::comes_back), else – |
//! | yes           | yes, or none  | `Enabled`       | listed  | enabled  | listed              |
//!
//! \* Left out instead for a command that [`Decl::hide_when_off`] (Cancel Check and Cancel Move), in the menu bar and the main menu ([`Command::listed_in_bar`]).
//!
//! `why` is the service's answer for the torrents it can't be done to, where that's what stops it
//! ([`Command::offer`]), and none where something else does (nothing selected, a dialog up, a rule
//! of its own). A surface that greys a command says it in the item's tip, in `client::display`'s
//! words ([`Offer::why`]). One answer is the app's to act on: an undo putting the selected torrents
//! back (#468, [`Context::put_back`]). The service refuses their commands until they're back
//! (nothing waits behind a put-back), so what they'd do shows greyed where the menus list it, and
//! comes on by itself once they're back.
//!
//! `when` rests on three things: the part of the screen that offers it being shown ([`Mounted`]:
//! each view registers its commands as it's built, so a style's screen that leaves one out leaves it
//! offered nowhere), the selection, and what the service lists as each torrent's actions
//! (`proto::Actions`), never on a guess: Open and Reveal also on the disk, looked at once as the
//! menu or the palette opens (`model::Looked`, #307). What a command does is Phantom's
//! (`model`), never a view's.

use std::collections::BTreeSet;

use client::display::Sentence;
use client::display::app::Copied;
use proto::{Action, Answer, Priority, TorrentCommand, TorrentId, TorrentInfo, TorrentRefusal};
use rune::Tx;
use rune_kit::TableState;

use crate::listed::listed_enum;
use crate::model::layout::PaneTab;
use crate::model::settings::{SettingsWindow, Side, Tab};
use crate::model::zoom::{Step, Zoom};
use crate::model::{Looked, Phantom, on_disk, selected_in_pane, selected_torrents};
use crate::shortcuts::{Chord, Keys, Named, PLATFORM, chord};
use crate::style::theme::{Appearance, Theme};
use crate::ui::Icon;
use crate::windows::Which;

/// What a command does: in the window `H`, for itself `C`.
pub type Run<C, H> = fn(&mut H, C, &mut Tx);
/// What a torrent command does, to the torrents it's told, in the list's order: the selected ones, or the
/// one of a palette's group. It never reads the selection.
pub type RunOn = fn(&mut Phantom, OnTorrents, &[TorrentId], &mut Tx);

/// A command, declared once: `C` is its kind, `R` how it's run.
pub struct Decl<C: 'static, R> {
    /// What a test, a script or a menu picks it by.
    pub id: &'static str,
    /// Whether the menu bar and the main menu (☰) leave it out while it can't be done, instead of
    /// greying it (the row menu and the palette leave out what can't be done, except that the row
    /// menu greys a torrent's commands while an Undo puts it back). For the few that only matter in
    /// a state (a check or a move under way): greyed, they'd be noise in every torrent's menu. Judged as if the window had the keyboard:
    /// what's behind a dialog is greyed, not left out, so the menu keeps its shape.
    pub hide_when_off: bool,
    /// Its name: what the palette filters by, and the menus show unless they word it for the
    /// selection ([`OnTorrents::wording`]).
    pub name: &'static str,
    /// What a style draws beside it, by `ui::Icon`, never a drawing: each style resolves it
    /// (`Ui::icon`). None where it has none: the priorities, which the file menu marks with a check.
    pub icon: Option<Icon>,
    /// Its keys, the one shown first; none for most. A few are others off macOS.
    pub keys: Keys,
    /// Other names the palette finds it by, never shown.
    pub keywords: &'static [&'static str],
    /// Where it can appear at all.
    pub scope: Scope,
    /// Whether it can be done now, where it appears; none: always.
    pub when: Option<fn(&Context, C) -> bool>,
    /// What it does.
    pub run: R,
}

impl<C, R> Decl<C, R> {
    pub fn spec(&self) -> Spec {
        Spec { id: self.id, name: self.name, icon: self.icon, keys: self.keys.on(PLATFORM), keywords: self.keywords }
    }
}

/// What every surface shows of a command, whatever its kind: the window-free part of its [`Decl`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: Option<Icon>,
    /// Its keys on this platform: which of them do it now, and what's shown, [`Command::keys_in`] says.
    pub keys: &'static [Chord],
    pub keywords: &'static [&'static str],
}

listed_enum! {
    /// What's open over the Settings window: at most one ([`crate::model::settings::Over`]). Save as… is no
    /// sheet: it's a line on the Appearance tab, with nothing behind it.
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub enum Sheet {
        #[default]
        Closed,
        /// A theme's editor sheet.
        Theme,
        /// The App icon's sheet.
        AppIcon,
        /// The App icon's Customize, over its row.
        Customize,
    }
}

/// Where an entry (a command, a setting, a place) can appear at all: in these windows, with one of
/// these open over Settings; and whether the palette lists it at once there. Plain data, so a test can
/// list every place an entry can be.
///
/// What the palette lists at once acts on what's selected or current, or on the app as a whole. What's
/// one of a set (a tab, a page, a priority, a saved theme), an on or off setting or a button of the page
/// or sheet in front is [`Scope::triggered_by_name`]. An entry that would replace a sheet over Settings has no
/// sheet but [`Sheet::Closed`] in its scope, so neither window offers it while one's open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Scope {
    pub windows: &'static [Which],
    pub sheets: &'static [Sheet],
    /// The palette lists it only once a trigger word is typed: its name and keywords are its triggers
    /// ([`Entry::triggers`](crate::model::palette::Entry::triggers)).
    pub triggered_by_name: bool,
}

impl Scope {
    /// The main window, whatever is open over Settings: the selection's commands, and Settings….
    pub const MAIN: Scope = Scope { windows: &[Which::Main], sheets: &Sheet::ALL, triggered_by_name: false };
    /// Both windows, with nothing over Settings: what picking it would replace a sheet.
    pub const CLOSED: Scope = Scope { windows: &Which::ALL, sheets: &[Sheet::Closed], triggered_by_name: false };
    /// Anywhere: the app's commands that leave a sheet as it is.
    pub const EVERYWHERE: Scope = Scope { windows: &Which::ALL, sheets: &Sheet::ALL, triggered_by_name: false };

    /// Settings, with one of `sheets` open over it (or, with `Closed`, none): a button of that sheet or
    /// of the page.
    pub const fn over(sheets: &'static [Sheet]) -> Scope {
        Scope { windows: &[Which::Settings], sheets, triggered_by_name: true }
    }

    /// The same, its name and keywords its triggers.
    pub const fn triggered_by_name(self) -> Scope {
        Scope { triggered_by_name: true, ..self }
    }

    pub fn holds(&self, window: Which, sheet: Sheet) -> bool {
        self.windows.contains(&window) && self.sheets.contains(&sheet)
    }
}
/// How a surface offers a command in a context ([`Command::offer`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Out of its scope: shown nowhere.
    Hidden,
    /// In its scope, but it can't be done now: the menu bar greys it, the palette leaves it out, and
    /// the row and file menus grey it if it [comes back](Offer::comes_back), else leave it out.
    /// With the service's answer that stops it, where one does.
    Disabled(Option<Answer>),
    Enabled,
}

impl Offer {
    /// Why it can't be done now, as a greyed item's tip says it (`client::display`): the service's
    /// answer, "Already paused", "Coming back from an Undo"; none where it isn't the service's.
    pub fn why(&self) -> Option<Sentence> {
        match self {
            Offer::Disabled(Some(answer)) => client::display::torrents::why_off(&[answer]),
            Offer::Disabled(None) | Offer::Hidden | Offer::Enabled => None,
        }
    }

    /// It's off only while an undo puts its torrents back (#468): it comes on by itself, so the
    /// row and file menus list it greyed.
    pub fn comes_back(&self) -> bool {
        matches!(self, Offer::Disabled(Some(answer)) if coming_back(answer))
    }

    pub fn enabled(&self) -> bool {
        *self == Offer::Enabled
    }
}

/// What `when` is asked as if, to find why a command is off ([`Command::offer`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Assume {
    /// Things as they are.
    Nothing,
    /// The torrents an undo is putting back were back.
    Back,
    /// Every torrent did what the service says it doesn't.
    Done,
}

/// What has the keyboard, as the menu bar sees it; the palette and the menus, which are what has
/// it while they're open, are in [`Focus::List`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The window is in front, nothing over it but the notices.
    List,
    /// As `List`, the details pane's file list having the focus: the menu bar's to see.
    Files,
    /// As `List`, a text field of the window having the focus: ⌫ and ⌘⌫ are its own.
    Field,
    /// A dialog, a menu or the palette is over the window. This and the two below are only the
    /// menu bar's to see (the main menu's, off the Mac).
    Modal,
    /// A panel of macOS's (a file picker, About) has the keyboard.
    Panel,
    /// Another window is in front, or none.
    Away,
}

/// Where a surface is, and what's there: what every `when` reads.
#[derive(Clone)]
pub struct Context<'a> {
    pub window: Which,
    /// Settings' tab.
    pub tab: Tab,
    pub sheet: Sheet,
    pub focus: Focus,
    /// The main window's selected torrents.
    pub selected: Selected<'a>,
    /// The selected files of the torrent the details pane shows.
    pub files: Option<(&'a TorrentInfo, Vec<&'a proto::File>)>,
    /// That torrent is a file: its file is the torrent (#358, Q5).
    pub pane_is_file: bool,
    /// What the last look at the disk found: what Open and Reveal show.
    pub looked: Looked,
    /// The commands the screen shown offers; none: every one.
    pub mounted: Option<&'a Mounted>,
    /// There's a change ⌘Z would take back (`changes::can_undo`): with a sheet over Settings open,
    /// only one of its own steps.
    pub undo: bool,
    /// The status bar has a notice.
    pub notices: bool,
    /// The zoom of every window.
    pub zoom: Zoom,
    /// The Theme sheet's theme, while it's open.
    pub look: Option<ThemeSheet>,
    /// What Customize's Restore Defaults has to restore, while its sheet is open.
    pub customize: Option<CustomizeSheet>,
    /// The details pane's tab in sight; none while the pane is closed.
    pub tab_in_sight: Option<PaneTab>,
    /// The current theme's Save as… is on: its line isn't open already.
    pub can_save_as: bool,
    /// The App icon has an Edit…: it has settings of its own.
    pub can_edit_icon: bool,
    /// The selected torrents an undo is putting back, as their actions say ([`put_back`]).
    pub put_back: BTreeSet<TorrentId>,
    /// Which of Resume and Pause their one key does ([`toggle`]).
    pub toggle: OnTorrents,
    /// What `when` is asked as if: set only in the copies [`Command::offer`] asks why of.
    pub(crate) assume: Assume,
}

/// Whether an undo is putting torrent `t` back (#468): the service refuses what it would do, as
/// being put back.
pub fn put_back(t: &TorrentInfo) -> bool {
    Action::ALL.into_iter().any(|a| coming_back(t.actions.get(a)))
}

fn coming_back(answer: &Answer) -> bool {
    matches!(answer, Answer::Refused { why: TorrentRefusal::BeingPutBack })
}

/// What the Theme sheet over Settings shows.
#[derive(Clone)]
pub struct ThemeSheet {
    pub theme: Theme,
}

/// What Restore Defaults reads of the App icon's Customize sheet: in each half, Light's first,
/// whether the icon has a setting that isn't at its default, and whether another icon is in each half.
#[derive(Clone, Copy)]
pub struct CustomizeSheet {
    pub restorable: [bool; 2],
    pub apart: bool,
}

impl<'a> Context<'a> {
    /// Nowhere in particular: nothing selected, nothing open, nothing to undo.
    pub fn empty(window: Which, focus: Focus) -> Context<'a> {
        Context {
            window,
            tab: Tab::default(),
            sheet: Sheet::Closed,
            focus,
            selected: Selected { torrents: Vec::new() },
            files: None,
            pane_is_file: false,
            looked: Looked::default(),
            mounted: None,
            undo: false,
            notices: false,
            zoom: Zoom::ACTUAL,
            look: None,
            customize: None,
            tab_in_sight: None,
            can_save_as: false,
            can_edit_icon: false,
            put_back: BTreeSet::new(),
            toggle: OnTorrents::Pause,
            assume: Assume::Nothing,
        }
    }

    /// The main window's, with `focus`: the selection, the pane's files, what's mounted.
    pub fn main(s: &'a Phantom, focus: Focus) -> Context<'a> {
        Context {
            files: selected_in_pane(&s.table, &s.torrents, &s.pane),
            toggle: toggle(s),
            ..Context::with(s, focus, Selected::of(&s.table, &s.torrents))
        }
    }

    /// The main window's, as if torrent `t` alone were selected: what its row's toggle acts on. Every row in sight asks as
    /// the view is built, so it goes through no list of torrents.
    pub fn row(s: &'a Phantom, t: &'a TorrentInfo) -> Context<'a> {
        Context::with(s, Focus::List, Selected { torrents: vec![t] })
    }

    /// The main window's with `selected`, but for what the real selection alone has: its files, and what Space does to it.
    fn with(s: &'a Phantom, focus: Focus, selected: Selected<'a>) -> Context<'a> {
        Context {
            put_back: selected.torrents.iter().filter(|t| put_back(t)).map(|t| t.id).collect(),
            selected,
            pane_is_file: s.pane.details.as_ref().is_some_and(|d| d.is_file),
            looked: s.looked.clone(),
            mounted: Some(&s.mounted),
            undo: crate::changes::can_undo(s),
            notices: !s.bar.entries().is_empty(),
            zoom: s.zoom.borrow().get(),
            sheet: s.settings_told.sheet,
            tab_in_sight: s.screen.pane_tabbed.get().then(|| s.prefs.tab()),
            ..Context::empty(Which::Main, focus)
        }
    }

    /// The zoom commands are on: also with Settings in front, as Add File is (its key works there
    /// too), but not behind a dialog or a panel.
    fn zoom_open(&self) -> bool {
        !matches!(self.focus, Focus::Modal | Focus::Panel)
    }

    /// The window has the keyboard and nothing's over it.
    pub fn live(&self) -> bool {
        matches!(self.focus, Focus::List | Focus::Files | Focus::Field)
    }

    /// The screen shown offers `command`: a view registered it.
    pub fn offers(&self, command: impl Into<Command>) -> bool {
        self.mounted.is_none_or(|m| m.offers(command))
    }

    /// A torrent command, live and mounted, that some selected torrent does.
    pub fn any(&self, c: OnTorrents) -> bool {
        self.live() && self.offers(c) && self.selected.torrents.iter().any(|t| self.does(t, c))
    }

    /// A command that copies a value some selected torrent has (`has`): live and mounted, as
    /// [`Context::any`], for those torrents alone.
    pub fn some(&self, c: OnTorrents, has: fn(&TorrentInfo) -> bool) -> bool {
        self.live() && self.offers(c) && self.selected.torrents.iter().any(|t| self.does(t, c) && has(t))
    }

    /// One that some selected torrent does and whose location was on disk at the last look: Open and
    /// Reveal show those, and skip the others.
    pub fn shown(&self, c: OnTorrents) -> bool {
        // Reveal also where only the destination is: it opens that.
        let place = |t: &TorrentInfo| if c == OnTorrents::Reveal { self.looked.reveals(t.id) } else { self.looked.opens(t.id) };
        self.live() && self.offers(c) && self.selected.torrents.iter().any(|t| place(t) && self.does(t, c))
    }

    /// One that the one torrent selected does.
    pub fn one(&self, c: OnTorrents) -> bool {
        self.selected.torrents.len() == 1 && self.all(c)
    }

    /// One that every selected torrent does, some being selected.
    pub fn all(&self, c: OnTorrents) -> bool {
        let torrents = &self.selected.torrents;
        self.live() && self.offers(c) && !torrents.is_empty() && torrents.iter().all(|t| self.does(t, c))
    }

    /// A file command, live and mounted, that the pane's torrent does with files selected.
    pub fn pane(&self, c: OnFiles) -> bool {
        self.live() && self.offers(c) && self.files.as_ref().is_some_and(|(t, _)| c.action().is_none_or(|a| self.acts(t, a)))
    }

    /// A file command that copies a value some selected file has (`has`).
    pub fn some_file(&self, c: OnFiles, has: fn(&proto::File) -> bool) -> bool {
        self.pane(c) && self.files.as_ref().is_some_and(|(_, files)| files.iter().any(|f| has(f)))
    }

    /// Whether torrent `t` does command `c`: as the service lists its actions; asked as if the
    /// torrents being put back were back, what it would do once it is; asked as if every one did
    /// it, whether only the service's answers stop it.
    fn does(&self, t: &TorrentInfo, c: OnTorrents) -> bool {
        c.action().is_none_or(|a| self.acts(t, a))
    }

    fn acts(&self, t: &TorrentInfo, a: Action) -> bool {
        match self.assume {
            Assume::Nothing => t.actions.does(a),
            Assume::Back => t.actions.does(a) || coming_back(t.actions.get(a)),
            Assume::Done => true,
        }
    }

    /// One file selected, and the pane's torrent renames it (#358): of a torrent that is a file, its
    /// file is the torrent, which Rename… renames (Q5); of a folder, a Place.
    pub fn one_file_renames(&self, c: OnFiles) -> bool {
        let one = self.files.as_ref().is_some_and(|(_, files)| files.len() == 1);
        let action = if self.pane_is_file { Some(Action::Rename) } else { c.action() };
        one && self.live() && self.offers(c) && self.files.as_ref().is_some_and(|(t, _)| action.is_none_or(|a| self.acts(t, a)))
    }

    /// Some selected file is on disk (#276: what's at its path, not what it downloaded) and was at
    /// its path at the last look: Open and Reveal show those, and skip the others.
    pub fn some_file_shown(&self) -> bool {
        self.files.as_ref().is_some_and(|(_, files)| files.iter().any(|f| self.looked.opens_file(f.index, on_disk(f))))
    }

    pub fn some_file_on_disk(&self) -> bool {
        self.files.as_ref().is_some_and(|(_, files)| files.iter().any(|f| on_disk(f)))
    }

    /// The open sheet (the Look's or Customize's) has something to restore in `side`.
    pub fn restorable(&self, side: Side) -> bool {
        match (&self.look, &self.customize) {
            (Some(l), _) => crate::model::settings::restorable(&l.theme, side),
            (None, Some(c)) => side.appearances().iter().any(|&a| c.restorable[usize::from(a == Appearance::Dark)]),
            (None, None) => false,
        }
    }

    /// The open sheet shows another style (the Look's) or icon (Customize's) in each half.
    pub fn two_styles(&self) -> bool {
        match (&self.look, &self.customize) {
            (Some(l), _) => l.theme.light.style.id() != l.theme.dark.style.id(),
            (None, Some(c)) => c.apart,
            (None, None) => false,
        }
    }
}

const OPEN_KEYS: Keys = Keys::all(&[chord(Named::Letter('o'), true, false), chord(Named::Return, false, false)]);
const COPY_KEYS: Keys = Keys::all(&[chord(Named::Letter('c'), true, false)]);
/// Resume's and Pause's: one key, which does the one [`toggle`] says ([`Command::keys_in`]).
const TOGGLE_KEYS: Keys = Keys::all(&[chord(Named::Space, false, false)]).in_list();
const REVEAL_KEYS: Keys = Keys::all(&[chord(Named::Letter('o'), true, true)]);
/// ⌘⌫ on macOS, as Finder's Move to Trash; Ctrl+Delete elsewhere, where Backspace is only text's.
const DELETE_KEYS: Keys = Keys::all(&[chord(Named::Backspace, true, false)]).off_mac(&[chord(Named::Delete, true, false)]);
/// ⌫ on macOS; Delete elsewhere.
const REMOVE_KEYS: Keys = Keys::all(&[chord(Named::Backspace, false, false)]).off_mac(&[chord(Named::Delete, false, false)]);
const ADD_FILE_KEYS: Keys = Keys::all(&[chord(Named::Letter('a'), true, true)]);
const UNDO_KEYS: Keys = Keys::all(&[chord(Named::Letter('z'), true, false)]);
const PALETTE_KEYS: Keys = Keys::all(&[chord(Named::Letter('p'), true, false)]);
/// ⌘+ is shown; ⌘= (the same key on a US keyboard, with no ⇧) does the same.
const ZOOM_IN_KEYS: Keys = Keys::all(&[chord(Named::Letter('+'), true, false), chord(Named::Letter('='), true, false)]);
const ZOOM_OUT_KEYS: Keys = Keys::all(&[chord(Named::Letter('-'), true, false)]);
const ACTUAL_SIZE_KEYS: Keys = Keys::all(&[chord(Named::Letter('0'), true, false)]);

listed_enum! {
    /// What can be done to the selected torrents, in the order the row menu and the palette list them.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OnTorrents {
        Resume,
        Pause,
        Check,
        CancelCheck,
        CancelMove,
        Open,
        Reveal,
        MoveTo,
        Rename,
        /// The copies are not the service's to decide: what they copy is in the listing. Copy ▸ in the
        /// row menu holds them, in this order; the palette lists each.
        CopyName,
        CopyPath,
        CopyHash,
        CopyMagnet,
        /// Only for a renamed torrent.
        CopyOriginalName,
        /// Remove (keeping files), at once.
        Remove,
        Delete,
    }
}

/// Sends `what` for the torrents of `ids` `action` applies to.
fn send(s: &mut Phantom, ids: &[TorrentId], action: Action, what: TorrentCommand) {
    use crate::model::{applying, command};
    command(&mut *s.service, &applying(&s.torrents, ids, action), what)
}

/// What Reveal is also found by: the other word for the name its platform gives it ("Reveal in
/// Finder", "Show in Files").
#[cfg(target_os = "macos")]
const REVEAL_KEYWORDS: &[&str] = &["show", "locate", "find", "folder", "browse"];
#[cfg(not(target_os = "macos"))]
const REVEAL_KEYWORDS: &[&str] = &["reveal", "locate", "find", "folder", "browse"];

impl OnTorrents {
    /// Pause, Resume, Check, Cancel check, Cancel move, Move to… (#270: those that can't move are
    /// skipped), Remove and Delete are offered for the selected torrents they apply to, and act on
    /// those (Remove and Delete not while a field has ⌫ and ⌘⌫);
    /// Open and Reveal for the selected torrents whose location is on disk (the others are skipped),
    /// Reveal also where only its destination is (it opens that), Copy magnet link for all selected;
    /// Rename… only for exactly one.
    pub fn decl(self) -> Decl<OnTorrents, RunOn> {
        use crate::model::opening::show_torrents;
        use crate::platform::Show;
        use client::display;
        let scope = Scope::MAIN;
        match self {
            OnTorrents::Resume => Decl {
                id: "resume",
                hide_when_off: false,
                name: display::app::resume(),
                icon: Some(Icon::Resume),
                keys: TOGGLE_KEYS,
                keywords: &["start", "continue", "play", "unpause"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, _| {
                    let ids = crate::model::applying(&s.torrents, ids, Action::Resume);
                    crate::model::replacing::resume(s, &ids)
                },
            },
            OnTorrents::Pause => Decl {
                id: "pause",
                hide_when_off: false,
                name: display::app::pause(),
                icon: Some(Icon::Pause),
                keys: TOGGLE_KEYS,
                keywords: &["stop", "halt", "suspend", "hold"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, _| send(s, ids, Action::Pause, TorrentCommand::Pause),
            },
            OnTorrents::Check => Decl {
                id: "check",
                hide_when_off: false,
                name: display::app::check_files(),
                icon: Some(Icon::Verify),
                keys: Keys::NONE,
                keywords: &["verify", "integrity", "hash", "validate"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, _| send(s, ids, Action::Check, TorrentCommand::Check),
            },
            OnTorrents::CancelCheck => Decl {
                id: "cancel-check",
                hide_when_off: true,
                name: display::app::cancel_check(),
                icon: Some(Icon::CancelCheck),
                keys: Keys::NONE,
                keywords: &["abort"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, _| send(s, ids, Action::CancelCheck, TorrentCommand::CancelCheck),
            },
            OnTorrents::CancelMove => Decl {
                id: "cancel-move",
                hide_when_off: true,
                name: display::moving::cancel_move(),
                icon: Some(Icon::CancelMove),
                keys: Keys::NONE,
                keywords: &["abort"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, _| send(s, ids, Action::CancelMove, TorrentCommand::CancelMove),
            },
            OnTorrents::Open => Decl {
                id: "open",
                hide_when_off: false,
                name: display::app::open(),
                icon: Some(Icon::Open),
                keys: OPEN_KEYS,
                keywords: &["launch", "view", "run"],
                scope,
                when: Some(|ctx, c| ctx.shown(c)),
                run: |s, _, ids, _| show_torrents(s, ids, Show::Open),
            },
            OnTorrents::Reveal => Decl {
                id: "reveal",
                hide_when_off: false,
                name: display::app::reveal(),
                icon: Some(Icon::Reveal),
                keys: REVEAL_KEYS,
                keywords: REVEAL_KEYWORDS,
                scope,
                when: Some(|ctx, c| ctx.shown(c)),
                run: |s, _, ids, _| show_torrents(s, ids, Show::Reveal),
            },
            OnTorrents::MoveTo => Decl {
                id: "move",
                hide_when_off: false,
                name: display::moving::move_to(),
                icon: Some(Icon::MoveTo),
                keys: Keys::NONE,
                keywords: &["relocate", "change", "folder", "directory", "location"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, tx| crate::model::moving::pick_folder(s, ids.to_vec(), None, tx),
            },
            OnTorrents::Rename => Decl {
                id: "rename",
                hide_when_off: false,
                name: display::moving::rename(),
                icon: Some(Icon::Rename),
                keys: Keys::NONE,
                keywords: &["name", "retitle", "change", "title"],
                scope,
                when: Some(|ctx, c| ctx.one(c)),
                run: |s, _, ids, tx| ids.iter().for_each(|id| crate::model::renaming::select_and_open(s, *id, tx)),
            },
            OnTorrents::CopyName => copy_decl("copy-name", Copied::Name, &["title", "clipboard"], |ctx, c| ctx.any(c)),
            OnTorrents::CopyPath => {
                copy_decl("copy-path", Copied::Path, &["location", "folder", "destination", "directory", "clipboard"], |ctx, c| {
                    ctx.some(c, |t| t.location.is_some())
                })
            }
            OnTorrents::CopyHash => {
                copy_decl("copy-hash", Copied::InfoHash, &["btih", "id", "identifier", "clipboard"], |ctx, c| ctx.any(c))
            }
            OnTorrents::CopyOriginalName => {
                copy_decl("copy-original-name", Copied::OriginalName, &["renamed", "before", "clipboard"], |ctx, c| {
                    ctx.some(c, |t| t.original_name.is_some())
                })
            }
            OnTorrents::CopyMagnet => Decl {
                id: "copy-magnet",
                hide_when_off: false,
                name: display::app::copy_magnet_link(),
                icon: Some(Icon::Copy),
                keys: COPY_KEYS,
                keywords: &["share", "uri", "url", "clipboard"],
                scope,
                when: Some(|ctx, c| ctx.any(c)),
                run: |s, _, ids, tx| crate::model::copy_magnet(s, ids, tx),
            },
            OnTorrents::Remove => Decl {
                id: "remove",
                hide_when_off: false,
                name: display::app::remove(),
                icon: Some(Icon::Remove),
                keys: REMOVE_KEYS,
                keywords: &["forget", "delete", "untrack", "clear"],
                scope,
                when: Some(|ctx, c| ctx.focus != Focus::Field && ctx.any(c)),
                run: |s, _, ids, _| crate::model::remove(s, ids, false),
            },
            OnTorrents::Delete => Decl {
                id: "delete",
                hide_when_off: false,
                name: display::app::delete(),
                icon: Some(Icon::Trash),
                keys: DELETE_KEYS,
                keywords: if cfg!(windows) { &["erase", "remove", "trash"] } else { &["erase", "remove", "trash", "bin"] },
                scope,
                when: Some(|ctx, c| ctx.focus != Focus::Field && ctx.any(c)),
                run: |s, _, ids, _| crate::model::remove(s, ids, true),
            },
        }
    }

    pub fn spec(self) -> Spec {
        self.decl().spec()
    }

    /// The service's action it rests on: the torrents it's offered for are those whose actions do it.
    pub fn action(self) -> Option<Action> {
        Some(match self {
            OnTorrents::Resume => Action::Resume,
            OnTorrents::Pause => Action::Pause,
            OnTorrents::Check => Action::Check,
            OnTorrents::CancelCheck => Action::CancelCheck,
            OnTorrents::CancelMove => Action::CancelMove,
            OnTorrents::Open => Action::Open,
            OnTorrents::Reveal => Action::Reveal,
            OnTorrents::MoveTo => Action::Move,
            OnTorrents::Rename => Action::Rename,
            OnTorrents::CopyName | OnTorrents::CopyPath | OnTorrents::CopyHash | OnTorrents::CopyMagnet | OnTorrents::CopyOriginalName => {
                return None;
            }
            OnTorrents::Remove => Action::Remove,
            OnTorrents::Delete => Action::Delete,
        })
    }

    /// As the menus and the palette word it for `n` torrents: Remove and Delete with the count, and
    /// Remove saying it keeps the files when Delete is beside it; Copy magnet link as "links" for
    /// several; the others by their name.
    pub fn wording(self, n: usize, can_delete: bool) -> String {
        use client::display;
        match self {
            OnTorrents::Remove => client::display::app::remove_choice(n, can_delete),
            OnTorrents::Delete => client::display::app::delete_choice(n),
            OnTorrents::CopyMagnet => display::app::copy_magnet_choice(n).into(),
            other => other.spec().name.into(),
        }
    }

    /// The row menu's groups, a separator between neighbours: what it does to the torrent, where its
    /// files are, its link, taking it off the list.
    pub fn group(self) -> u8 {
        match self {
            OnTorrents::Resume | OnTorrents::Pause | OnTorrents::Check | OnTorrents::CancelCheck | OnTorrents::CancelMove => 0,
            OnTorrents::Open | OnTorrents::Reveal | OnTorrents::MoveTo | OnTorrents::Rename => 1,
            OnTorrents::CopyName | OnTorrents::CopyPath | OnTorrents::CopyHash | OnTorrents::CopyMagnet | OnTorrents::CopyOriginalName => 2,
            OnTorrents::Remove | OnTorrents::Delete => 3,
        }
    }
}

impl OnTorrents {
    /// What a copy copies; none for the others, and for the magnet link, which has its own words.
    pub fn copies(self) -> Option<Copied> {
        match self {
            OnTorrents::CopyName => Some(Copied::Name),
            OnTorrents::CopyPath => Some(Copied::Path),
            OnTorrents::CopyHash => Some(Copied::InfoHash),
            OnTorrents::CopyOriginalName => Some(Copied::OriginalName),
            OnTorrents::Resume
            | OnTorrents::Pause
            | OnTorrents::Check
            | OnTorrents::CancelCheck
            | OnTorrents::CancelMove
            | OnTorrents::Open
            | OnTorrents::Reveal
            | OnTorrents::MoveTo
            | OnTorrents::Rename
            | OnTorrents::CopyMagnet
            | OnTorrents::Remove
            | OnTorrents::Delete => None,
        }
    }

    /// Whether it's one of Copy ▸'s items (the magnet link too).
    pub fn is_copy(self) -> bool {
        self.copies().is_some() || self == OnTorrents::CopyMagnet
    }
}

/// A copy of a torrent's value (#87): all alike but their id, words and what they need.
fn copy_decl(
    id: &'static str,
    what: Copied,
    keywords: &'static [&'static str],
    when: fn(&Context, OnTorrents) -> bool,
) -> Decl<OnTorrents, RunOn> {
    Decl {
        id,
        hide_when_off: false,
        name: client::display::app::copy_command(what, false),
        icon: Some(Icon::Copy),
        keys: Keys::NONE,
        keywords,
        scope: Scope::MAIN,
        when: Some(when),
        run: |s, c, ids, tx| {
            if let Some(what) = c.copies() {
                crate::model::copying::torrents(s, ids, what, tx)
            }
        },
    }
}

/// A copy of the selected files' value (#87), as [`copy_decl`].
fn copy_file_decl(
    id: &'static str,
    what: Copied,
    keys: Keys,
    keywords: &'static [&'static str],
    when: fn(&Context, OnFiles) -> bool,
) -> Decl<OnFiles, Run<OnFiles, Phantom>> {
    Decl {
        id,
        hide_when_off: false,
        name: client::display::app::copy_command(what, true),
        icon: Some(Icon::Copy),
        keys,
        keywords,
        scope: Scope::MAIN,
        when: Some(when),
        run: |s, c, tx| {
            if let Some(what) = c.copies() {
                crate::model::copying::files(s, what, tx)
            }
        },
    }
}

#[cfg(test)]
thread_local! {
    /// How many times the selection was looked up in the list of torrents.
    pub static LOOKED_UP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The selected torrents as the service lists them.
#[derive(Clone)]
pub struct Selected<'a> {
    pub torrents: Vec<&'a TorrentInfo>,
}

impl<'a> Selected<'a> {
    pub fn of(table: &TableState, torrents: &'a [TorrentInfo]) -> Selected<'a> {
        #[cfg(test)]
        LOOKED_UP.set(LOOKED_UP.get() + 1);
        let ids = selected_torrents(table);
        Selected { torrents: torrents.iter().filter(|t| ids.contains(&t.id)).collect() }
    }

    /// How many torrents the words of `c` count: for Remove and Delete those that go (the ones the
    /// service lists the action for), else every selected; with none that go (the menu greys it),
    /// every selected.
    pub fn counted(&self, c: OnTorrents) -> usize {
        let Some(action) = c.action().filter(|_| matches!(c, OnTorrents::Remove | OnTorrents::Delete)) else {
            return self.torrents.len();
        };
        match self.torrents.iter().filter(|t| t.actions.does(action)).count() {
            0 => self.torrents.len(),
            going => going,
        }
    }
}

/// The torrent commands available for the selection, in the list's order: those Enabled in the
/// window's list.
pub fn on_torrents(s: &Phantom) -> Vec<OnTorrents> {
    on_torrents_offered(s).into_iter().filter(|(_, offer)| offer.enabled()).map(|(c, _)| c).collect()
}

/// The torrent commands the row menu lists, in the list's order, each with how: Enabled, or
/// greyed while an undo puts the selection back ([`Offer::comes_back`], #468).
pub fn on_torrents_offered(s: &Phantom) -> Vec<(OnTorrents, Offer)> {
    let ctx = Context::main(s, Focus::List);
    let offered = OnTorrents::ALL.into_iter().map(|c| (c, Command::from(c).offer(&ctx)));
    offered.filter(|(_, offer)| offer.enabled() || offer.comes_back()).collect()
}

/// What row `t`'s toggle stands for ([`crate::model::toggle_icon`]: Pause or Resume), and how
/// it's offered for that torrent alone ([`Context::row`]): a click does it only where Enabled.
pub fn row_toggle(s: &Phantom, t: &TorrentInfo) -> (OnTorrents, Offer) {
    let command = match crate::model::toggle_icon(t) {
        Action::Pause => OnTorrents::Pause,
        _ => OnTorrents::Resume,
    };
    (command, Command::from(command).offer(&Context::row(s, t)))
}

/// What Space and Torrent ▸ Resume or Pause do to the selection, by its focused torrent (the
/// selected one the keyboard is on, else the first selected in the list): running, every selected
/// one pauses; otherwise every one resumes: the focused torrent's row toggle decides, so Space does what
/// that row's button does in every status (an Error resumes, which retries). Pause with nothing
/// selected, where neither can be done.
pub fn toggle(s: &Phantom) -> OnTorrents {
    let selected = selected_torrents(&s.table);
    let cursor = s.table.cursor().and_then(|id| id.parse().ok()).filter(|id| selected.contains(id));
    let focused = s.torrents.iter().find(|t| cursor.is_none_or(|id| t.id == id) && selected.contains(&t.id));
    let running = focused.is_none_or(|t| crate::model::toggle_icon(t) == Action::Pause);
    if running { OnTorrents::Pause } else { OnTorrents::Resume }
}

/// The commands the screen shown now offers, as its views registered them while they were built
/// (VS Code's `when` contexts, in effect): the torrent list registers the torrent commands, the
/// details pane's Files list the file commands. A command no view registered isn't offered anywhere:
/// not in a menu, the palette or by its keys. The app's own commands ([`InApp`]) need no view.
///
/// It's rebuilt with each frame's view ([`Mounted::begin`]); between frames, handlers read what
/// the last one registered.
#[derive(Default)]
pub struct Mounted(std::cell::RefCell<Vec<Command>>);

impl Mounted {
    /// A new frame's view begins: nothing is registered yet.
    pub fn begin(&self) {
        self.0.borrow_mut().clear();
    }

    /// A view that's being built offers `commands`.
    pub fn offer<C: Into<Command>>(&self, commands: impl IntoIterator<Item = C>) {
        self.0.borrow_mut().extend(commands.into_iter().map(Into::into));
    }

    /// Whether the screen shown offers `command`: a view registered it, or it's the app's.
    pub fn offers(&self, command: impl Into<Command>) -> bool {
        let command = command.into();
        matches!(command, Command::App(_)) || self.0.borrow().contains(&command)
    }
}

listed_enum! {
    /// What can be done to the selected files of the torrent the details pane shows (#151).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OnFiles {
        Open,
        Reveal,
        /// Gives the one selected file a new name in its folder (#358).
        Rename,
        /// Places the selected files in a folder of their torrent's (#358).
        MoveToFolder,
        /// The copies, in the file menu's Copy ▸ in this order; the palette lists each. What they copy is
        /// in the listing, so the service decides nothing.
        CopyName,
        CopyPath,
        /// Only for a placed file: its name and path inside the torrent as published.
        CopyOriginalName,
        CopyOriginalPath,
        /// Sets every selected file to this priority; checked while they all have it.
        Priority(Priority) => [Priority::High, Priority::Normal, Priority::Low, Priority::Off],
        /// Sets them Off, then moves those on disk to the Trash.
        MoveToTrash,
    }
}

impl OnFiles {
    /// Does what it says to the selected files.
    pub fn run(self, s: &mut Phantom, tx: &mut Tx) {
        (self.decl().run)(s, self, tx)
    }

    /// The same keys as the torrent commands that do the same to a torrent: the file list keeps them
    /// for files while it has the focus. Offered only for what the service lists for the torrent
    /// (the four priorities for any selected file, and Move to Trash while a selected file is on
    /// disk: it moves only those), Open for the selected files that are on disk, as the service says
    /// and as the disk looked at when the menu opened says (#307); Reveal for those, or, while the
    /// torrent's destination is on disk, for files that aren't (it shows its folder, else the torrent's).
    /// Rename… for exactly one file, where the torrent's Place (or, of a torrent that is a file, its
    /// Rename) does something; Move to Folder… for files of a torrent that is a folder, where its Place
    /// does: on a missing file too, as Reveal is (#358).
    pub fn decl(self) -> Decl<OnFiles, Run<OnFiles, Phantom>> {
        use crate::model::opening::show_file;
        use crate::model::{set_selected_files, trash_selected_files};
        use crate::platform::Show;
        use client::display;
        let scope = Scope::MAIN;
        match self {
            OnFiles::Open => Decl {
                id: "open",
                hide_when_off: false,
                name: display::app::open(),
                icon: Some(Icon::Open),
                keys: OPEN_KEYS,
                keywords: &["launch", "view", "run"],
                scope,
                when: Some(|ctx, c| ctx.some_file_shown() && ctx.pane(c)),
                run: |s, _, _| show_file(s, Show::Open),
            },
            OnFiles::Reveal => Decl {
                id: "reveal",
                hide_when_off: false,
                name: display::app::reveal(),
                icon: Some(Icon::Reveal),
                keys: REVEAL_KEYS,
                keywords: REVEAL_KEYWORDS,
                scope,
                when: Some(|ctx, c| ctx.pane(c) && (ctx.looked.reveals_files() || ctx.some_file_shown())),
                run: |s, _, _| show_file(s, Show::Reveal),
            },
            OnFiles::Priority(Priority::High) => Decl {
                id: "priority-high",
                hide_when_off: false,
                name: display::priority(Priority::High),
                icon: None,
                keys: Keys::NONE,
                keywords: &["first", "sooner", "before"],
                scope: scope.triggered_by_name(),
                when: Some(|ctx, c| ctx.pane(c)),
                run: |s, _, _| set_selected_files(s, Priority::High),
            },
            OnFiles::Priority(Priority::Normal) => Decl {
                id: "priority-normal",
                hide_when_off: false,
                name: display::priority(Priority::Normal),
                icon: None,
                keys: Keys::NONE,
                keywords: &["download", "include", "default"],
                scope: scope.triggered_by_name(),
                when: Some(|ctx, c| ctx.pane(c)),
                run: |s, _, _| set_selected_files(s, Priority::Normal),
            },
            OnFiles::Priority(Priority::Low) => Decl {
                id: "priority-low",
                hide_when_off: false,
                name: display::priority(Priority::Low),
                icon: None,
                keys: Keys::NONE,
                keywords: &["last", "later", "after"],
                scope: scope.triggered_by_name(),
                when: Some(|ctx, c| ctx.pane(c)),
                run: |s, _, _| set_selected_files(s, Priority::Low),
            },
            OnFiles::Priority(Priority::Off) => Decl {
                id: "priority-off",
                hide_when_off: false,
                name: display::priority(Priority::Off),
                icon: None,
                keys: Keys::NONE,
                keywords: &["skip", "exclude", "ignore", "disable"],
                scope: scope.triggered_by_name(),
                when: Some(|ctx, c| ctx.pane(c)),
                run: |s, _, _| set_selected_files(s, Priority::Off),
            },
            OnFiles::Rename => Decl {
                id: "rename",
                hide_when_off: false,
                name: display::moving::rename(),
                icon: Some(Icon::Rename),
                keys: Keys::NONE,
                keywords: &["name", "retitle", "change"],
                scope,
                when: Some(|ctx, c| ctx.one_file_renames(c)),
                run: |s, _, _| crate::model::placing::open_rename(s),
            },
            OnFiles::MoveToFolder => Decl {
                id: "move-to-folder",
                hide_when_off: false,
                name: display::moving::move_to_folder_files(),
                icon: Some(Icon::MoveTo),
                keywords: &["organize", "subfolder", "directory", "relocate"],
                keys: Keys::NONE,
                scope,
                when: Some(|ctx, c| !ctx.pane_is_file && ctx.pane(c)),
                run: |s, _, _| crate::model::placing::open_folders(s),
            },
            OnFiles::CopyName => copy_file_decl("copy-file-name", Copied::Name, Keys::NONE, &["title", "clipboard"], |ctx, c| ctx.pane(c)),
            OnFiles::CopyPath => {
                let words: &[&str] = &["location", "folder", "directory", "clipboard"];
                copy_file_decl("copy-file-path", Copied::Path, COPY_KEYS, words, |ctx, c| ctx.pane(c))
            }
            OnFiles::CopyOriginalName => copy_file_decl(
                "copy-original-file-name",
                Copied::OriginalName,
                Keys::NONE,
                &["renamed", "before", "clipboard"],
                |ctx, c| ctx.some_file(c, |f| f.original.is_some()),
            ),
            OnFiles::CopyOriginalPath => copy_file_decl(
                "copy-original-file-path",
                Copied::OriginalPath,
                Keys::NONE,
                &["renamed", "moved", "before", "clipboard"],
                |ctx, c| ctx.some_file(c, |f| f.original.is_some()),
            ),
            OnFiles::MoveToTrash => Decl {
                id: "trash",
                hide_when_off: false,
                name: display::app::move_to_trash(),
                icon: Some(Icon::Trash),
                keys: DELETE_KEYS,
                // What the systems call it besides the name here.
                keywords: if cfg!(windows) { &["delete", "erase", "trash", "discard"] } else { &["delete", "erase", "bin", "discard"] },
                scope,
                when: Some(|ctx, c| ctx.some_file_on_disk() && ctx.pane(c)),
                run: |s, _, _| trash_selected_files(s),
            },
        }
    }

    pub fn spec(self) -> Spec {
        self.decl().spec()
    }

    /// The service's action it rests on; none for the copies, which only read the listing.
    pub fn action(self) -> Option<Action> {
        Some(match self {
            OnFiles::Open => Action::Open,
            OnFiles::Reveal => Action::Reveal,
            OnFiles::Priority(_) => Action::SetPriority,
            OnFiles::Rename | OnFiles::MoveToFolder => Action::PlaceFiles,
            OnFiles::CopyName | OnFiles::CopyPath | OnFiles::CopyOriginalName | OnFiles::CopyOriginalPath => return None,
            OnFiles::MoveToTrash => Action::TrashFiles,
        })
    }

    /// What a copy copies; none for the others.
    pub fn copies(self) -> Option<Copied> {
        match self {
            OnFiles::CopyName => Some(Copied::Name),
            OnFiles::CopyPath => Some(Copied::Path),
            OnFiles::CopyOriginalName => Some(Copied::OriginalName),
            OnFiles::CopyOriginalPath => Some(Copied::OriginalPath),
            OnFiles::Open | OnFiles::Reveal | OnFiles::Rename | OnFiles::MoveToFolder | OnFiles::Priority(_) | OnFiles::MoveToTrash => None,
        }
    }

    /// The file menu's groups: where it is, where it goes (its name, its folder), the copies
    /// (Copy ▸), the priorities under their title, the Trash.
    pub fn group(self) -> u8 {
        match self {
            OnFiles::Open | OnFiles::Reveal => 0,
            OnFiles::Rename | OnFiles::MoveToFolder => 1,
            OnFiles::CopyName | OnFiles::CopyPath | OnFiles::CopyOriginalName | OnFiles::CopyOriginalPath => 2,
            OnFiles::Priority(_) => 3,
            OnFiles::MoveToTrash => 4,
        }
    }
}

/// The file commands available for the selected files of the torrent the pane shows, in the list's
/// order: those Enabled; none with no file selected.
pub fn on_files(s: &Phantom) -> Vec<OnFiles> {
    on_files_offered(s).into_iter().filter(|(_, offer)| offer.enabled()).map(|(c, _)| c).collect()
}

/// The file commands the file menu lists, in the list's order, each with how: Enabled, or greyed
/// while an undo puts the pane's torrent back ([`Offer::comes_back`], #468).
pub fn on_files_offered(s: &Phantom) -> Vec<(OnFiles, Offer)> {
    let ctx = Context::main(s, Focus::List);
    let offered = OnFiles::ALL.into_iter().map(|c| (c, Command::from(c).offer(&ctx)));
    offered.filter(|(_, offer)| offer.enabled() || offer.comes_back()).collect()
}

listed_enum! {
    /// What isn't about a selection.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum InApp {
        AddFile,
        /// The newest change, a torrent action's or a setting's (#255); the menu bar's Edit ▸ Undo too.
        Undo,
        /// The notices' popover's Dismiss all, for the palette while there's a notice (#1513).
        DismissAll,
        /// The list's columns in the order the palette's second step lists them, to sort by one.
        SortBy,
        /// The list header's menu of columns, opened by the keyboard.
        Columns,
        /// A tab of the details pane that isn't in sight, for the one torrent selected: it opens the
        /// pane too.
        ShowTab(PaneTab) => [PaneTab::Files, PaneTab::Info],
        /// Opens the command palette.
        Palette,
        /// The next zoom step up, for every window (#1018).
        ZoomIn,
        /// The next zoom step down.
        ZoomOut,
        /// Back to 100%.
        ActualSize,
    }
}

impl InApp {
    pub fn decl(self) -> Decl<InApp, Run<InApp, Phantom>> {
        match self {
            InApp::AddFile => Decl {
                id: "add-file",
                hide_when_off: false,
                name: client::display::app::add_file(),
                icon: Some(Icon::AddFile),
                keys: ADD_FILE_KEYS,
                keywords: &["open", "torrent", "import", "new", "download"],
                scope: Scope::EVERYWHERE,
                // Also with Settings in front, or no window: the main one comes back for it.
                when: Some(|ctx, _| !matches!(ctx.focus, Focus::Modal | Focus::Panel)),
                run: |s, _, tx| crate::model::add_torrent_file(s, tx),
            },
            InApp::Undo => Decl {
                id: "undo",
                hide_when_off: false,
                name: client::display::app::undo(),
                icon: Some(Icon::Undo),
                keys: UNDO_KEYS,
                keywords: &["revert", "back", "rollback", "restore"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.undo),
                run: |s, _, _| crate::changes::press(s),
            },
            InApp::DismissAll => Decl {
                id: "dismiss-all",
                hide_when_off: false,
                name: client::display::app::dismiss_all_notices(),
                icon: Some(Icon::Close),
                keys: Keys::NONE,
                keywords: &["clear", "close", "notifications", "errors", "messages"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.live() && ctx.notices),
                run: |s, _, _| s.bar.dismiss_all(),
            },
            InApp::SortBy => Decl {
                id: "sort-by",
                hide_when_off: false,
                name: client::display::app::sort_by(),
                icon: None,
                keys: Keys::NONE,
                keywords: &["order", "column", "arrange"],
                scope: Scope::EVERYWHERE,
                when: None,
                run: |s, _, tx| crate::model::palette::sort_by(s, tx),
            },
            InApp::Columns => Decl {
                id: "columns",
                hide_when_off: false,
                name: client::display::app::columns(),
                icon: None,
                keys: Keys::NONE,
                keywords: &["show", "hide", "table", "header"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.live()),
                run: |s, _, tx| crate::views::columns_menu::open_by_header(s, tx),
            },
            InApp::ShowTab(tab) => Decl {
                id: match tab {
                    PaneTab::Files => "show-files",
                    PaneTab::Info => "show-info",
                },
                hide_when_off: false,
                name: client::display::app::show_tab(tab.title()),
                icon: None,
                keys: Keys::NONE,
                keywords: match tab {
                    PaneTab::Files => &["details", "contents"],
                    PaneTab::Info => &["details", "about", "properties"],
                },
                scope: Scope::MAIN.triggered_by_name(),
                when: Some(|ctx, c| {
                    ctx.live() && ctx.selected.torrents.len() == 1 && matches!(c, InApp::ShowTab(tab) if ctx.tab_in_sight != Some(tab))
                }),
                run: |s, c, _| {
                    if let InApp::ShowTab(tab) = c {
                        s.prefs.set_tab(tab);
                        s.screen.pane_opened.set(true);
                    }
                },
            },
            // It opens with nothing to list too: never listed itself.
            InApp::Palette => Decl {
                id: "palette",
                hide_when_off: false,
                name: client::display::app::command_palette(),
                icon: Some(Icon::Search),
                keys: PALETTE_KEYS,
                keywords: &[],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.live()),
                run: |s, _, _| crate::model::palette::open(s),
            },
            // The zoom is the app's: both windows show it, so a key works in either, and the
            // palette and the View menu offer it where it can still change.
            InApp::ZoomIn => Decl {
                id: "zoom-in",
                hide_when_off: false,
                name: client::display::app::zoom_in(),
                icon: Some(Icon::ZoomIn),
                keys: ZOOM_IN_KEYS,
                keywords: &["bigger", "larger", "magnify", "scale", "text"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.zoom_open() && ctx.zoom.zoomed_in().is_some()),
                run: |s, _, tx| crate::model::zoom::apply(s, Step::In, tx),
            },
            InApp::ZoomOut => Decl {
                id: "zoom-out",
                hide_when_off: false,
                name: client::display::app::zoom_out(),
                icon: Some(Icon::ZoomOut),
                keys: ZOOM_OUT_KEYS,
                keywords: &["smaller", "shrink", "scale", "text"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.zoom_open() && ctx.zoom.zoomed_out().is_some()),
                run: |s, _, tx| crate::model::zoom::apply(s, Step::Out, tx),
            },
            InApp::ActualSize => Decl {
                id: "actual-size",
                hide_when_off: false,
                name: client::display::app::actual_size(),
                icon: Some(Icon::ActualSize),
                keys: ACTUAL_SIZE_KEYS,
                keywords: &["reset", "zoom", "default", "100", "scale", "text"],
                scope: Scope::EVERYWHERE,
                when: Some(|ctx, _| ctx.zoom_open() && ctx.zoom != Zoom::ACTUAL),
                run: |s, _, tx| crate::model::zoom::apply(s, Step::Actual, tx),
            },
        }
    }

    pub fn spec(self) -> Spec {
        self.decl().spec()
    }

    /// As the palette words it: Undo names what it takes back, as Edit ▸ Undo does ("Undo Remove of
    /// Album").
    pub fn wording(self, s: &Phantom) -> String {
        match self {
            InApp::Undo => crate::changes::menu_title(s),
            other => other.spec().name.into(),
        }
    }
}

listed_enum! {
    /// What Settings' own buttons do, in the palette (#434): the open sheet's (leaving it, resetting it,
    /// adding an image), and with none open the Appearance tab's (#1685). Each acts in the Settings
    /// window, as its button does, and is listed once a word of it is typed.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum OnSheet {
        /// Done: keeps what was done in it.
        Done,
        /// Cancel: puts everything back as it was when the sheet opened.
        Cancel,
        /// Restore Defaults in this half (or both), on a theme's sheet and on Customize.
        Restore(Side) => [Side::Only(Appearance::Light), Side::Only(Appearance::Dark), Side::Both],
        /// The App icon's sheet's Add image….
        AddImage,
        /// The current theme's Save as….
        SaveAs,
        /// The App icon's Edit…, which opens Customize.
        EditIcon,
    }
}

impl OnSheet {
    /// Restore Defaults is offered only where there's something to restore, in one half while a
    /// style (or icon) is in each.
    pub fn decl(self) -> Decl<OnSheet, Run<OnSheet, SettingsWindow>> {
        use crate::model::settings as st;
        let (keys, icon) = (Keys::NONE, None);
        // A theme's sheet and the App icon's Customize: what's done in them is kept only by Done.
        let scope = Scope::over(&[Sheet::Theme, Sheet::Customize]);
        let page = Scope::over(&[Sheet::Closed]);
        match self {
            OnSheet::Done => Decl {
                id: "done",
                hide_when_off: false,
                name: client::display::app::done(),
                icon,
                keys,
                keywords: &["save", "apply", "ok", "close", "finish"],
                scope: Scope::over(&[Sheet::Theme, Sheet::AppIcon, Sheet::Customize]),
                when: None,
                run: |w, _, _| st::done_over(w),
            },
            OnSheet::Cancel => Decl {
                id: "cancel",
                hide_when_off: false,
                name: client::display::app::cancel(),
                icon,
                keys,
                keywords: &["discard", "dismiss", "revert"],
                scope,
                when: None,
                run: |w, _, _| st::close_over(w),
            },
            OnSheet::Restore(Side::Both) => Decl {
                id: "restore-both",
                hide_when_off: false,
                name: client::display::app::restore_defaults(),
                icon,
                keys,
                keywords: &["reset", "factory", "original"],
                scope,
                when: Some(|ctx, _| ctx.restorable(Side::Both)),
                run: |w, _, _| st::customize::restore_sheet_defaults(w, Side::Both),
            },
            OnSheet::Restore(Side::Only(Appearance::Light)) => Decl {
                id: "restore-light",
                hide_when_off: false,
                name: client::display::app::restore_light_defaults(),
                icon,
                keys,
                keywords: &["reset", "factory", "original", "light", "sun"],
                scope,
                when: Some(|ctx, _| ctx.two_styles() && ctx.restorable(Side::Only(Appearance::Light))),
                run: |w, _, _| st::customize::restore_sheet_defaults(w, Side::Only(Appearance::Light)),
            },
            OnSheet::Restore(Side::Only(Appearance::Dark)) => Decl {
                id: "restore-dark",
                hide_when_off: false,
                name: client::display::app::restore_dark_defaults(),
                icon,
                keys,
                keywords: &["reset", "factory", "original", "dark", "moon"],
                scope,
                when: Some(|ctx, _| ctx.two_styles() && ctx.restorable(Side::Only(Appearance::Dark))),
                run: |w, _, _| st::customize::restore_sheet_defaults(w, Side::Only(Appearance::Dark)),
            },
            OnSheet::AddImage => Decl {
                id: "add-image",
                hide_when_off: false,
                name: client::display::app::add_image(),
                icon,
                keys,
                keywords: &["icon", "picture", "custom"],
                scope: Scope::over(&[Sheet::AppIcon]),
                when: None,
                run: |w, _, tx| st::choose_image(w, tx),
            },
            OnSheet::SaveAs => Decl {
                id: "save-as",
                hide_when_off: false,
                name: client::display::app::save_as(),
                icon,
                keys,
                keywords: &["theme", "keep", "preset", "new"],
                scope: page,
                when: Some(|ctx, _| ctx.tab == Tab::Appearance && ctx.can_save_as),
                run: |w, _, _| st::themes::save_as(w),
            },
            OnSheet::EditIcon => Decl {
                id: "edit-icon",
                hide_when_off: false,
                name: client::display::app::edit_app_icon(),
                icon,
                keys,
                keywords: &["customize", "tile", "dock", "logo"],
                scope: page,
                when: Some(|ctx, _| ctx.tab == Tab::Appearance && ctx.can_edit_icon),
                run: |w, _, _| st::customize::open(w),
            },
        }
    }

    pub fn spec(self) -> Spec {
        self.decl().spec()
    }
}

/// Any command, of any kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Torrents(OnTorrents),
    Files(OnFiles),
    App(InApp),
    Sheet(OnSheet),
}

/// A declaration's scope, and whether its `when` holds in `ctx`.
fn graded<C: Copy, R>(d: Decl<C, R>, c: C, ctx: &Context) -> (Scope, bool) {
    (d.scope, d.when.is_none_or(|when| when(ctx, c)))
}

impl Command {
    pub fn spec(self) -> Spec {
        match self {
            Command::Torrents(c) => c.spec(),
            Command::Files(c) => c.spec(),
            Command::App(c) => c.spec(),
            Command::Sheet(c) => c.spec(),
        }
    }

    /// The keys that do it in `ctx`, the shown one first: its declared ones, unless they'd do something
    /// else there. Resume and Pause share theirs, which does the one [`toggle`] says; and what has the
    /// keyboard may take a torrent's: the file list every one, a field those of the torrent list alone
    /// ([`Keys::in_list`]).
    pub fn keys_in(self, ctx: &Context) -> &'static [Chord] {
        let keys = self.spec().keys;
        let Command::Torrents(c) = self else { return keys };
        let the_others = matches!(c, OnTorrents::Resume | OnTorrents::Pause) && c != ctx.toggle;
        let taken = match ctx.focus {
            Focus::Files => true,
            Focus::Field => self.keys().list_only,
            Focus::List | Focus::Modal | Focus::Panel | Focus::Away => false,
        };
        if the_others || taken { &[] } else { keys }
    }

    /// The key every surface shows beside it in `ctx`.
    pub fn hint(self, ctx: &Context) -> Option<String> {
        self.keys_in(ctx).first().map(|k| k.hint())
    }

    /// Its keys on every platform; [`Spec::keys`] has this one's.
    pub fn keys(self) -> Keys {
        match self {
            Command::Torrents(c) => c.decl().keys,
            Command::Files(c) => c.decl().keys,
            Command::App(c) => c.decl().keys,
            Command::Sheet(c) => c.decl().keys,
        }
    }

    /// Where it can appear at all.
    pub fn scope(self) -> Scope {
        match self {
            Command::Torrents(c) => c.decl().scope,
            Command::Files(c) => c.decl().scope,
            Command::App(c) => c.decl().scope,
            Command::Sheet(c) => c.decl().scope,
        }
    }

    /// How it's offered in `ctx`: Hidden out of its scope, Enabled where its `when` holds, else
    /// Disabled, with why where the service's answers are what stops it:
    ///
    /// - "being put back", where it holds as if the torrents an undo puts back were back;
    /// - else, where it holds as if every torrent did it, the answer of those that don't, the one
    ///   `client::display::torrents::why_off` words (the most common, a refusal first);
    /// - else none: something else stops it (nothing selected, a dialog, the disk, its own rule).
    pub fn offer(self, ctx: &Context) -> Offer {
        let (scope, now) = self.graded(ctx);
        let holds = |assume| self.graded(&Context { assume, ..ctx.clone() }).1;
        match (scope.holds(ctx.window, ctx.sheet), now) {
            (false, _) => Offer::Hidden,
            (true, true) => Offer::Enabled,
            (true, false) if !ctx.put_back.is_empty() && holds(Assume::Back) => {
                Offer::Disabled(Some(Answer::Refused { why: TorrentRefusal::BeingPutBack }))
            }
            (true, false) if holds(Assume::Done) => Offer::Disabled(self.answer(ctx)),
            (true, false) => Offer::Disabled(None),
        }
    }

    /// Whether it's Enabled in `ctx`, with no look at why not: what a list of many torrents asks of each.
    pub fn enabled(self, ctx: &Context) -> bool {
        let (scope, now) = self.graded(ctx);
        now && scope.holds(ctx.window, ctx.sheet)
    }

    fn graded(self, ctx: &Context) -> (Scope, bool) {
        match self {
            Command::Torrents(c) => graded(c.decl(), c, ctx),
            Command::Files(c) => graded(c.decl(), c, ctx),
            Command::App(c) => graded(c.decl(), c, ctx),
            Command::Sheet(c) => graded(c.decl(), c, ctx),
        }
    }

    /// The answer the service gives for this command on the torrents it acts on in `ctx` that don't
    /// do it, the one [`client::display::torrents::why_off`] words; none for the app's and the
    /// sheet's, which aren't the service's.
    fn answer(self, ctx: &Context) -> Option<Answer> {
        let (action, torrents) = match self {
            Command::Torrents(c) => (c.action()?, ctx.selected.torrents.clone()),
            Command::Files(c) => (c.action()?, ctx.files.iter().map(|(t, _)| *t).collect()),
            Command::App(_) | Command::Sheet(_) => return None,
        };
        let off: Vec<&Answer> = torrents.iter().map(|t| t.actions.get(action)).filter(|a| **a != Answer::Does).collect();
        let why = client::display::torrents::why_off(&off)?;
        off.into_iter().find(|a| client::display::torrents::why_off(&[a]).as_ref() == Some(&why)).cloned()
    }

    /// Whether the menu bar and the main menu list it in `ctx`: not for a command that hides when
    /// off ([`Decl::hide_when_off`]) while it can't be done, even with the keyboard on the window;
    /// everything else is listed, greyed as [`Command::offer`] says.
    pub fn listed_in_bar(self, ctx: &Context) -> bool {
        let hides = match self {
            Command::Torrents(c) => c.decl().hide_when_off,
            Command::Files(c) => c.decl().hide_when_off,
            Command::App(c) => c.decl().hide_when_off,
            Command::Sheet(c) => c.decl().hide_when_off,
        };
        let offer = self.offer(&Context { focus: Focus::List, ..ctx.clone() });
        !hides || !matches!(offer, Offer::Disabled(_)) || offer.comes_back()
    }

    /// Every command, each kind in its list's order.
    pub fn all() -> impl Iterator<Item = Command> {
        let torrents = OnTorrents::ALL.into_iter().map(Command::Torrents);
        let files = OnFiles::ALL.into_iter().map(Command::Files);
        let app = InApp::ALL.into_iter().map(Command::App);
        torrents.chain(files).chain(app).chain(OnSheet::ALL.into_iter().map(Command::Sheet))
    }
}

impl From<OnSheet> for Command {
    fn from(c: OnSheet) -> Command {
        Command::Sheet(c)
    }
}

impl From<OnTorrents> for Command {
    fn from(c: OnTorrents) -> Command {
        Command::Torrents(c)
    }
}

impl From<OnFiles> for Command {
    fn from(c: OnFiles) -> Command {
        Command::Files(c)
    }
}

impl From<InApp> for Command {
    fn from(c: InApp) -> Command {
        Command::App(c)
    }
}

/// Does what `command` says to the torrents of `ids`: what the row menu, the menu bar, the keys and the
/// palette run.
pub fn run_on_torrents(s: &mut Phantom, command: OnTorrents, ids: &[TorrentId], tx: &mut Tx) {
    (command.decl().run)(s, command, ids, tx)
}

/// Does what `command` says.
pub fn run_in_app(s: &mut Phantom, command: InApp, tx: &mut Tx) {
    (command.decl().run)(s, command, tx)
}

#[cfg(test)]
mod tests {
    use super::*;

    use proto::{Answer, Status};

    fn torrent(id: u64, does: &[Action]) -> TorrentInfo {
        let actions =
            proto::Actions::new(|a| if does.contains(&a) { Answer::Does } else { Answer::DoesNothing { why: proto::Why::AlreadyStopped } });
        TorrentInfo {
            id,
            info_hash: format!("{id:040x}"),
            name: Some(format!("t{id}")),
            status: Status::Downloading,
            content: None,
            uploaded_bytes: 0,
            download_bytes_per_sec: 0,
            upload_bytes_per_sec: 0,
            live_peers: 0,
            original_name: None,
            trackers: Vec::new(),
            location: None,
            actions,
        }
    }

    const EVERY: [Action; 9] = [
        Action::Resume,
        Action::Check,
        Action::Open,
        Action::Reveal,
        Action::Move,
        Action::Rename,
        Action::Remove,
        Action::Delete,
        Action::CancelMove,
    ];

    /// Every torrent command, for every selection of up to three torrents that each do some of
    /// the actions, on disk or not: offered exactly as its rule says.
    #[test]
    fn a_torrent_command_is_offered_by_its_rule_for_every_selection() {
        let sets: [&[Action]; 4] =
            [&[], &EVERY, &[Action::Pause, Action::Remove], &[Action::Resume, Action::Delete, Action::Remove, Action::Open]];
        for n in 0..=3usize {
            for pick in 0..sets.len().pow(n as u32) {
                let torrents: Vec<TorrentInfo> =
                    (0..n).map(|i| torrent(i as u64, sets[pick / sets.len().pow(i as u32) % sets.len()])).collect();
                // Whose location is on disk, and whose destination: none, all, or only the first.
                for (there, beside) in (0..3usize).flat_map(|there| (0..3usize).map(move |beside| (there, beside))) {
                    let pick = |kind: usize, i: usize| match kind {
                        0 => false,
                        1 => true,
                        _ => i == 0,
                    };
                    let ids =
                        |kind: usize| torrents.iter().enumerate().filter(|(i, _)| pick(kind, *i)).map(|(_, t)| t.id).collect::<Vec<_>>();
                    let selected = Selected { torrents: torrents.iter().collect() };
                    let looked = Looked::found(ids(there), ids(beside));
                    let ctx = Context { selected, looked, ..Context::empty(Which::Main, Focus::List) };
                    for c in OnTorrents::ALL {
                        let does = |t: &TorrentInfo| c.action().is_none_or(|a| t.actions.does(a));
                        let (any, all) = (torrents.iter().any(does), n > 0 && torrents.iter().all(does));
                        let want = match c {
                            OnTorrents::Open => torrents.iter().enumerate().any(|(i, t)| pick(there, i) && does(t)),
                            OnTorrents::Reveal => torrents.iter().enumerate().any(|(i, t)| (pick(there, i) || pick(beside, i)) && does(t)),
                            OnTorrents::Rename => n == 1 && all,
                            // The copies of a value only some torrents have.
                            OnTorrents::CopyPath => torrents.iter().any(|t| t.location.is_some()),
                            OnTorrents::CopyOriginalName => torrents.iter().any(|t| t.original_name.is_some()),
                            _ => any,
                        };
                        let enabled = Command::from(c).offer(&ctx) == Offer::Enabled;
                        assert_eq!(enabled, want, "{c:?} for {n} torrents, there: {there}, beside: {beside}");
                    }
                }
            }
        }
    }

    /// A command that can't be done carries the service's answer where that's what stops it: of the
    /// selected torrents that don't do it, the answer most have, a refusal first; "being put back"
    /// where it would be on once they're back; none where something else stops it.
    #[test]
    fn an_offer_off_carries_the_services_answer_where_that_is_what_stops_it() {
        use proto::{TorrentRefusal as R, Why};
        let with = |id, answer: fn(Action) -> Answer| TorrentInfo { actions: proto::Actions::new(answer), ..torrent(id, &[]) };
        let offer = |c: OnTorrents, torrents: &[&TorrentInfo], focus| {
            let ctx = Context { selected: Selected { torrents: torrents.to_vec() }, ..Context::empty(Which::Main, focus) };
            Command::from(c).offer(&ctx)
        };
        let (a, b) = (torrent(0, &[Action::Resume]), torrent(1, &[Action::Resume]));
        let paused = Offer::Disabled(Some(Answer::DoesNothing { why: Why::AlreadyStopped }));
        assert_eq!(offer(OnTorrents::Pause, &[&a, &b], Focus::List), paused);
        assert_eq!(paused.why().as_ref().map(Sentence::as_str), Some("Already paused"));
        assert!(!paused.comes_back());
        assert_eq!(offer(OnTorrents::Pause, &[&a, &b], Focus::Modal), Offer::Disabled(None), "a dialog stops it, not the service");
        let (c, d) = (torrent(2, &[Action::Rename]), torrent(3, &[Action::Rename]));
        assert_eq!(offer(OnTorrents::Rename, &[&c, &d], Focus::List), Offer::Disabled(None), "two selected stop it");

        let deleting = with(4, |a| if a == Action::Remove { Answer::Refused { why: R::Deleting } } else { Answer::Does });
        let removes = torrent(5, &[Action::Remove]);
        assert_eq!(offer(OnTorrents::Remove, &[&removes, &deleting], Focus::List), Offer::Enabled, "it's done to the one that can");
        let refused = offer(OnTorrents::Remove, &[&deleting], Focus::List);
        assert_eq!(refused, Offer::Disabled(Some(Answer::Refused { why: R::Deleting })), "the answer of the one that doesn't");

        let checking = |id| with(id, |_| Answer::DoesNothing { why: Why::AlreadyChecking });
        let moving = with(6, |_| Answer::Refused { why: R::Moving });
        let (e, f) = (checking(7), checking(8));
        let most = offer(OnTorrents::Check, &[&e, &moving, &f], Focus::List);
        assert_eq!(most.why().as_ref().map(Sentence::as_str), Some("Already being checked"), "the answer most have");

        let back = with(9, |_| Answer::Refused { why: R::BeingPutBack });
        let ctx = Context {
            selected: Selected { torrents: vec![&back, &a] },
            put_back: [back.id].into(),
            ..Context::empty(Which::Main, Focus::List)
        };
        let off = Command::from(OnTorrents::Resume).offer(&Context { selected: Selected { torrents: vec![&back] }, ..ctx.clone() });
        assert!(off.comes_back(), "{off:?}");
        assert_eq!(off.why().as_ref().map(Sentence::as_str), Some("Coming back from an Undo"));
        assert_eq!(
            Command::from(OnTorrents::Remove).offer(&ctx).why().as_ref().map(Sentence::as_str),
            Some("Coming back from an Undo"),
            "off for it alone"
        );
    }

    /// With nothing selected no torrent command is offered.
    #[test]
    fn nothing_selected_offers_no_torrent_command() {
        let ctx = Context {
            selected: Selected { torrents: Vec::new() },
            looked: Looked::found([0], [0]),
            ..Context::empty(Which::Main, Focus::List)
        };
        assert!(OnTorrents::ALL.iter().all(|c| Command::from(*c).offer(&ctx) == Offer::Disabled(None)));
    }

    /// Every command has a name, and no two that can be offered in the same window with the same
    /// sheet open (their scopes) share an id or a key; but a torrent's and a file's, whose keys are
    /// pressed in two lists: the file list keeps its own for files while it has the focus
    /// (`shortcuts::on_file_key`).
    #[test]
    fn no_two_commands_in_one_scope_share_an_id_or_a_key() {
        for window in Which::ALL {
            for sheet in Sheet::ALL {
                let here: Vec<Command> = Command::all().filter(|c| c.scope().holds(window, sheet)).collect();
                for (i, a) in here.iter().enumerate() {
                    assert!(!a.spec().name.is_empty());
                    for b in &here[i + 1..] {
                        if matches!((a, b), (Command::Torrents(_), Command::Files(_)) | (Command::Files(_), Command::Torrents(_))) {
                            continue;
                        }
                        assert_ne!(a.spec().id, b.spec().id, "{a:?} and {b:?} in {window:?}, {sheet:?}");
                        for toggle in [OnTorrents::Resume, OnTorrents::Pause] {
                            let ctx = Context { toggle, ..Context::empty(window, Focus::List) };
                            for key in a.keys_in(&ctx) {
                                assert!(!b.keys_in(&ctx).contains(key), "{key:?} is both {a:?}'s and {b:?}'s in {window:?}, {sheet:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// A command acting at once has no "…"; one that asks for more first (a folder, a name, a file)
    /// ends with it (Apple's rule).
    #[test]
    fn an_ellipsis_ends_only_a_command_that_asks_first() {
        for c in Command::all() {
            let asks = matches!(
                c,
                Command::Torrents(OnTorrents::MoveTo | OnTorrents::Rename)
                    | Command::Files(OnFiles::Rename | OnFiles::MoveToFolder)
                    | Command::App(InApp::AddFile | InApp::Palette | InApp::SortBy | InApp::Columns)
                    | Command::Sheet(OnSheet::SaveAs | OnSheet::EditIcon | OnSheet::AddImage)
            );
            assert_eq!(c.spec().name.ends_with('…'), asks, "{c:?}");
        }
    }

    /// The same deed has the same icon and keys, whether on torrents or on files.
    #[test]
    fn a_file_command_looks_like_the_torrent_command_it_mirrors() {
        for (file, torrent) in [
            (OnFiles::Open, OnTorrents::Open),
            (OnFiles::Reveal, OnTorrents::Reveal),
            (OnFiles::Rename, OnTorrents::Rename),
            (OnFiles::MoveToFolder, OnTorrents::MoveTo),
            (OnFiles::MoveToTrash, OnTorrents::Delete),
        ] {
            assert_eq!((file.spec().icon, file.spec().keys), (torrent.spec().icon, torrent.spec().keys), "{file:?}");
        }
    }

    /// Every command but the palette itself (never listed) has some.
    #[test]
    fn every_listed_command_has_keywords() {
        for c in Command::all() {
            assert_eq!(c.spec().keywords.is_empty(), c == Command::App(InApp::Palette), "{c:?}");
        }
    }
}
