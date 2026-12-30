//! How a theme's editor ends, whatever the two windows have run of each other by then
//! (`changes::session`, *What the end of a sheet changes, and when*).
//!
//! Settings and the main window each run their own frames: what one posts the other runs a frame
//! of its own later, and the person may act in Settings any number of times in between. The steps
//! here act in Settings at once (the handler a key or a button runs, with no frame) and run a
//! frame of one window at a time, so every order of "Settings did this" and "the main window
//! heard of that" comes up. After each step:
//!
//! - the themes are what the person's own acts make them: a discard leaves what its sheet
//!   opened on, Done what its sheet showed, and nothing changes them later but a ⌘Z pressed in the
//!   sheet that's still open, which goes back to a state that sheet has been in;
//! - a Theme sheet is open exactly when the person opened one and hasn't ended it;
//! - what's kept (`gui.json`'s part) is what the last Done or change outside a sheet left, checked
//!   at a quit and at the end.
//!
//! At the end, every sheet closed and both windows settled, ⌘Z takes back one step per Done that
//! changed something and per change made outside a sheet, newest first, each to what was there
//! before it: no step goes back to what a discard dropped.

use std::cell::RefCell;
use std::rc::Rc;

use proptest::prelude::*;

use super::super::{Desk, FRAME, desk};
use super::{cmd, config, open_with_shortcut};
use crate::changes::{Target, Themes};
use crate::model::palette::{Host, Place};
use crate::model::settings::{self as st, Side, Tab, themes};
use crate::service::MemoryService;
use crate::style::ThemeHalf;
use crate::style::saved::{Name, Saved, SavedTheme};
use crate::style::setting::{Rgb, Value};
use crate::style::theme::{Appearance, Looks, Theme};

/// What the person does, or a frame of one window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Edit… on the current theme, in Settings.
    EditActive,
    /// Edit… on the saved theme, if it's there.
    EditSaved,
    /// The Accent of what the sheet edits set to the color `0`.
    Set(u8),
    /// ⌘Z in Settings: with a Theme sheet open, its newest step; with no sheet open, the newest
    /// change of all.
    Undo,
    Done,
    Cancel,
    Escape,
    CmdW,
    /// The window's close button.
    CloseButton,
    /// ⌘Q: what's kept is checked.
    Quit,
    /// From the main window's palette: a tab, App icon…, Edit look….
    PaletteTab,
    PaletteAppIcon,
    PaletteEdit,
    /// The saved theme's ◐ chip, with no sheet open.
    Chip,
    /// The saved theme's Delete, with no sheet open.
    Delete,
    /// A frame of Settings alone: it runs what the main window posted.
    Settings,
    /// A frame of the main window alone: it runs what Settings posted.
    Main,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        6 => Just(Step::EditActive),
        6 => Just(Step::EditSaved),
        12 => (0u8..3).prop_map(Step::Set),
        10 => Just(Step::Undo),
        8 => Just(Step::Done),
        4 => Just(Step::Cancel),
        2 => Just(Step::Escape),
        4 => Just(Step::CmdW),
        1 => Just(Step::CloseButton),
        1 => Just(Step::Quit),
        2 => Just(Step::PaletteTab),
        2 => Just(Step::PaletteAppIcon),
        2 => Just(Step::PaletteEdit),
        2 => Just(Step::Chip),
        1 => Just(Step::Delete),
        6 => Just(Step::Settings),
        6 => Just(Step::Main),
    ]
}

/// A Theme sheet the person opened and hasn't ended.
struct Open {
    /// Which, of those opened.
    no: usize,
    target: Target,
    /// The themes as it opened.
    opened: Themes,
    /// Every state it has been in: one of its ⌘Z goes back to one of them.
    history: Vec<Themes>,
}

/// A ⌘Z pressed in Settings that the main window hasn't run.
enum Pressed {
    /// In the sheet `0`: its newest step, if it has one.
    Sheet(usize),
    /// With no sheet open: the newest change, which was from these themes.
    Outside(Themes),
}

/// What the main window posted to Settings and Settings hasn't run.
enum Posted {
    /// The undo of a step of the sheet `0`, if a ⌘Z found one.
    Undo(usize),
    /// The undo of a change, back to these themes: it shows at the themes, so the sheet
    /// open by then, if any, ends as any going elsewhere does.
    UndoOutside(Themes),
    Place(Place),
}

/// What the app must show and keep, by the person's acts alone.
struct Model {
    themes: Themes,
    open: Option<Open>,
    opened: usize,
    /// The ⌘Zs pressed, which the main window hasn't run.
    pressed: Vec<Pressed>,
    posted: Vec<Posted>,
    /// The themes before each change ⌘Z has a step for, oldest first.
    steps: Vec<Themes>,
}

impl Model {
    /// What `gui.json` holds: what the open sheet opened on, as only its Done keeps; else what's
    /// shown.
    fn kept(&self) -> &Themes {
        self.open.as_ref().map_or(&self.themes, |open| &open.opened)
    }

    fn discard(&mut self) {
        if let Some(open) = self.open.take() {
            self.themes = open.opened;
        }
    }

    fn edit(&mut self, target: Target) {
        if self.themes.get(&target).is_none() || self.open.as_ref().is_some_and(|open| open.target == target) {
            return;
        }
        self.discard();
        self.opened += 1;
        self.open = Some(Open { no: self.opened, target, opened: self.themes.clone(), history: vec![self.themes.clone()] });
    }

    /// A change outside a sheet: a step if it changed anything.
    fn change(&mut self, to: Themes) {
        if to != self.themes {
            let was = std::mem::replace(&mut self.themes, to);
            self.step(was);
        }
    }

    /// A step listed, back to `was`: the list keeps the last 20.
    fn step(&mut self, was: Themes) {
        self.steps.push(was);
        if self.steps.len() > crate::changes::machine::KEPT {
            self.steps.remove(0);
        }
    }
}

fn color(i: u8) -> Value {
    Value::Color(Some(Rgb::Srgb([[0x33, 0x66, 0xff], [0xff, 0x00, 0x00], [0x00, 0x99, 0x33]][i as usize])))
}

fn with_accent(mut themes: Themes, target: &Target, value: Value) -> Themes {
    let theme = match target {
        Target::Active => &mut themes.active,
        Target::Saved(name) => &mut themes.saved.iter_mut().find(|p| p.name == *name).expect("the sheet's preset").theme,
    };
    for appearance in Appearance::BOTH {
        assert!(theme.get_mut(appearance).settings.set("accent", value), "the sample theme has an Accent");
    }
    themes
}

fn night() -> Name {
    Name::parse("Night").unwrap()
}

/// What the app keeps of the themes, as it keeps it.
type Kept = (Rc<RefCell<Theme>>, Rc<RefCell<Vec<SavedTheme>>>);

/// Settings on Appearance, a saved theme Night beside the current theme, nothing open over it.
fn start() -> (Desk, Kept, Model) {
    let look = |rgb| {
        let mut look = ThemeHalf::defaults(crate::style::find("sample").unwrap());
        assert!(look.settings.set("accent", Value::Color(Some(Rgb::Srgb(rgb)))));
        Theme { light: look.clone(), dark: look }
    };
    let themes = Themes { active: look([0, 0, 0]), saved: vec![SavedTheme { name: night(), theme: look([0x10, 0x10, 0x40]) }] };
    let kept: Kept = (Rc::new(RefCell::new(themes.active.clone())), Rc::new(RefCell::new(themes.saved.clone())));
    let mut d = desk(MemoryService::new());
    let (active, saved) = kept.clone();
    *d.main.state.looks.borrow_mut() = Looks::new(themes.active.clone(), move |theme: &Theme| *active.borrow_mut() = theme.clone());
    d.settings.state.saved = Saved::new(themes.saved.clone(), move |list: &[SavedTheme]| *saved.borrow_mut() = list.to_vec());
    d.settle();
    open_with_shortcut(&mut d);
    d.settings.update(|s, _| st::show_tab(s, Tab::Appearance));
    d.settle();
    let model = Model { themes, open: None, opened: 0, pressed: Vec::new(), posted: Vec::new(), steps: Vec::new() };
    (d, kept, model)
}

fn shown(d: &Desk) -> Themes {
    Themes::of(&d.settings.state.looks.borrow(), &d.settings.state.saved)
}

fn target(d: &Desk) -> Option<Target> {
    d.settings.state.sheet.as_ref().and_then(|sheet| sheet.target().cloned())
}

fn over(d: &Desk) -> bool {
    d.settings.state.sheet.as_ref().is_some_and(st::SettingsSheet::over)
}

/// Settings, reopened if the person closed it.
fn settings(d: &mut Desk) {
    if d.settings.state.sheet.is_none() {
        d.settings.update(|s, _| st::open(s));
    }
}

/// ⌘Z in Settings, as its key handler runs it.
fn undo(d: &mut Desk) {
    d.settings.update(|s, tx| {
        crate::settings_on_key(s, &cmd('z'), tx);
    });
}

fn act(d: &mut Desk, m: &mut Model, step: Step) {
    match step {
        Step::EditActive => {
            settings(d);
            d.settings.update(|s, _| themes::edit_active(s));
            m.edit(Target::Active);
        }
        Step::EditSaved => {
            settings(d);
            d.settings.update(|s, _| themes::edit(s, 0));
            m.edit(Target::Saved(night()));
        }
        Step::Set(i) => {
            let Some(open) = &mut m.open else { return };
            d.settings.update(move |s, _| st::set_style(s, Side::Both, "accent", color(i)));
            m.themes = with_accent(m.themes.clone(), &open.target, color(i));
            open.history.push(m.themes.clone());
        }
        Step::Undo => match &m.open {
            Some(open) => {
                let no = open.no;
                undo(d);
                m.pressed.push(Pressed::Sheet(no));
            }
            // The App icon's sheet has no steps here: ⌘Z in it does nothing.
            None if over(d) => {}
            None => {
                settings(d);
                undo(d);
                // The main window runs the presses in order, after what Settings told it before: it
                // takes the newest change listed now.
                if let Some(was) = m.steps.pop() {
                    m.pressed.push(Pressed::Outside(was));
                }
            }
        },
        Step::Done => {
            // The App icon's sheet, if that's the one open, closes.
            d.settings.update(|s, _| {
                themes::close(s);
                st::close_icons(s);
            });
            if let Some(open) = m.open.take()
                && m.themes != open.opened
            {
                m.step(open.opened);
            }
        }
        Step::Cancel => {
            d.settings.update(|s, _| themes::cancel(s));
            m.discard();
        }
        Step::Escape => {
            // Escape closes the picker an undo opened first; then the sheet; then the window.
            let before = target(d);
            d.settings.update(|s, _| {
                if !st::escape(s) {
                    st::close(s);
                }
            });
            if before.is_some() && target(d).is_none() {
                m.discard();
            }
        }
        Step::CmdW => {
            d.settings.update(|s, tx| {
                crate::settings_on_key(s, &cmd('w'), tx);
            });
            m.discard();
        }
        Step::CloseButton => {
            d.settings.update(crate::settings_on_close);
            m.discard();
        }
        Step::Quit => {
            d.settings.update(|s, tx| {
                crate::settings_on_key(s, &cmd('q'), tx);
            });
        }
        Step::PaletteTab => post(d, m, Place::Tab(Tab::Network)),
        Step::PaletteAppIcon => post(d, m, Place::AppIcon),
        Step::PaletteEdit => post(d, m, Place::EditTheme),
        Step::Chip => {
            if over(d) || m.open.is_some() || m.themes.saved.is_empty() {
                return;
            }
            settings(d);
            d.settings.update(|s, _| themes::apply(s, 0, None));
            let to = Themes { active: m.themes.saved[0].theme.clone(), saved: m.themes.saved.clone() };
            m.change(to);
        }
        Step::Delete => {
            if over(d) || m.open.is_some() || m.themes.saved.is_empty() {
                return;
            }
            settings(d);
            d.settings.update(|s, _| themes::delete(s, 0));
            let to = Themes { active: m.themes.active.clone(), saved: Vec::new() };
            m.change(to);
        }
        Step::Main => {
            d.main.frame(FRAME);
            m.posted.extend(m.pressed.drain(..).map(|pressed| match pressed {
                Pressed::Sheet(no) => Posted::Undo(no),
                Pressed::Outside(was) => Posted::UndoOutside(was),
            }));
        }
        Step::Settings => {
            d.settings.frame(FRAME);
            // Whether a ⌘Z of the sheet still open ran: only that may change what's shown.
            let mut undone = false;
            for posted in std::mem::take(&mut m.posted) {
                match posted {
                    Posted::Undo(no) => undone |= m.open.as_ref().is_some_and(|open| open.no == no),
                    Posted::UndoOutside(was) => {
                        undone = false;
                        m.discard();
                        m.themes = was;
                    }
                    Posted::Place(Place::EditTheme) => {
                        if m.open.as_ref().is_none_or(|open| open.target != Target::Active) {
                            undone = false;
                        }
                        m.edit(Target::Active);
                    }
                    // A page leaves the sheet open over it.
                    Posted::Place(Place::Settings | Place::Tab(_)) => {}
                    Posted::Place(Place::AppIcon) => {
                        undone = false;
                        m.discard();
                    }
                }
            }
            if let (true, Some(open)) = (undone, &m.open) {
                let now = shown(d);
                assert!(open.history.contains(&now), "{step:?}: a ⌘Z in the open sheet goes back to a state that sheet was in");
                m.themes = now;
            }
        }
    }
}

/// A place asked from the main window's palette: Settings goes there once it runs a frame.
fn post(d: &mut Desk, m: &mut Model, place: Place) {
    d.main.update(move |s, tx| s.open_place(place, tx));
    m.posted.push(Posted::Place(place));
}

fn check(d: &Desk, m: &Model, after: &str) {
    assert_eq!(shown(d), m.themes, "{after}: the Themes are what the person's acts make them");
    assert_eq!(target(d), m.open.as_ref().map(|open| open.target.clone()), "{after}: the Theme sheet open");
}

fn check_kept(kept: &Kept, m: &Model, after: &str) {
    let now = Themes { active: kept.0.borrow().clone(), saved: kept.1.borrow().clone() };
    assert_eq!(&now, m.kept(), "{after}: what's kept");
}

/// Runs `steps`, each checked after; then closes what's open, settles, and takes every step back.
pub(super) fn run(steps: &[Step]) {
    let (mut d, kept, mut m) = start();
    for (i, &step) in steps.iter().enumerate() {
        act(&mut d, &mut m, step);
        check(&d, &m, &format!("step {i}, {step:?}"));
        if step == Step::Quit {
            check_kept(&kept, &m, &format!("step {i}, {step:?}"));
        }
    }
    // The windows hear all of each other; then whatever is open closes, discarding.
    for step in [Step::Main, Step::Settings, Step::Main, Step::Settings] {
        act(&mut d, &mut m, step);
        check(&d, &m, &format!("at the end, {step:?}"));
    }
    d.settings.update(|s, _| st::close_over(s));
    m.discard();
    for i in 0..4 {
        d.settle();
        check(&d, &m, &format!("settled {i}"));
    }
    check_kept(&kept, &m, "settled");
    let kept_steps = m.steps.len();
    assert_eq!(d.main.state.changes.state.list.len(), kept_steps, "a step per Done that changed something and per change outside a sheet");
    for (i, was) in m.steps.iter().rev().take(kept_steps).enumerate() {
        undo(&mut d);
        d.settle();
        assert_eq!(&shown(&d), was, "⌘Z {i}: back to what was there before that change");
        assert_eq!(target(&d), None, "⌘Z {i}: no sheet opens");
    }
    assert_eq!(d.main.state.changes.state.list.len(), 0, "nothing left for ⌘Z");
}

proptest! {
    #![proptest_config(config())]

    /// Whatever the person does and whenever each window runs its frames, a Theme sheet's end is
    /// settled as it ends: see the module's doc.
    #[test]
    fn a_theme_sheets_end_is_settled_at_once_whenever_the_windows_run(steps in proptest::collection::vec(step(), 1..40)) {
        run(&steps);
    }
}

use Step::{Cancel, Chip, CmdW, Delete, Done, EditActive, EditSaved, Main, PaletteEdit, Set, Settings, Undo};

/// ⌘W, then Edit… on the same theme and an edit before the main window has run a frame: the edit
/// stays, in the open sheet.
#[test]
fn an_edit_in_the_sheet_reopened_after_a_discard_stays() {
    run(&[EditActive, Set(0), Undo, CmdW, EditActive, Set(1), Main, Settings, Main, Settings]);
    run(&[EditActive, Set(0), CmdW, EditActive, Set(1), Main, Settings, Main, Settings]);
}

/// The same, Done pressed before the main window has run a frame: Done keeps the edit.
#[test]
fn done_in_the_sheet_reopened_after_a_discard_keeps_its_edit() {
    run(&[EditActive, Set(0), Undo, CmdW, EditActive, Set(1), Done, Main, Settings, Main, Settings]);
    run(&[EditActive, Set(0), CmdW, EditActive, Set(1), Done, Main, Settings, Main, Settings]);
}

/// A saved theme's sheet discarded by Edit… on the current theme (the palette's, and the button's),
/// that one edited and Done, all before the main window has run a frame: Done keeps the Active
/// look's edit, and the saved theme is as it was.
#[test]
fn done_in_the_sheet_that_opened_in_another_ones_place_keeps_its_edit() {
    run(&[EditSaved, Set(0), Undo, EditActive, Set(1), Done, Main, Settings, Main, Settings]);
    run(&[EditSaved, Set(0), PaletteEdit, Settings, Set(1), Done, Main, Settings, Main, Settings]);
    run(&[EditSaved, Set(0), EditActive, Done, Main, Settings, Main, Settings]);
}

/// A ◐ chip, or a Delete, pressed after a discard and before the main window has run a frame,
/// stays done.
#[test]
fn a_chip_or_a_delete_after_a_discard_stays_done() {
    run(&[EditActive, Set(0), Undo, Cancel, Chip, Main, Settings, Main, Settings]);
    run(&[EditActive, Set(0), CmdW, Chip, Main, Settings, Main, Settings]);
    run(&[EditActive, Set(0), Undo, Cancel, Delete, Main, Settings, Main, Settings]);
}

/// ⌘Z, then Done, then a ◐ chip before the main window has run a frame: Done kept what the sheet
/// showed, the chip stays applied, and ⌘Z takes the chip back first, then the sheet's visit.
#[test]
fn a_chip_after_done_stays_done_and_is_the_newer_step() {
    run(&[EditActive, Set(0), Set(1), Undo, Done, Chip, Main, Settings, Main, Settings]);
}

/// ⌘Z with no sheet open, then Edit… (or a palette place), before the main window has run a
/// frame: the ⌘Z takes the newest change back, a Done's or a ◐ chip's, and the sheet that opened
/// meanwhile ends, as when going elsewhere; the step isn't lost.
#[test]
fn a_cmd_z_with_no_sheet_open_then_edit_before_the_next_frame_takes_its_step_back() {
    run(&[EditActive, Set(0), Done, Undo, EditActive, Main, Settings, Main, Settings]);
    run(&[EditActive, Set(0), Done, Undo, EditSaved, Set(1), Main, Settings, Main, Settings]);
    run(&[Chip, Undo, EditActive, Main, Settings, Main, Settings]);
    run(&[Chip, Undo, PaletteEdit, Main, Settings, Main, Settings]);
}

/// ⌘Z in the sheet, run by both windows, which focuses the Accent's field on the color it went
/// back to; then the Accent set again and Done: Done keeps the color set last, not the field's
/// older text (#653).
#[test]
fn done_after_an_undo_in_the_sheet_keeps_the_color_set_since() {
    run(&[EditActive, Set(0), Undo, Main, Settings, Set(0), Done]);
}
