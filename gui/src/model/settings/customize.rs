//! The App icon's Customize sheet (#417): the settings of the family of the icon shown
//! ([`crate::style::icon::family`]), a Light and a Dark value each, set as they're picked, drawn at once, and kept in `gui.json` once by Done in the App icon's row and
//! tiles. A color setting's swatch opens the color picker beside it, whose buttons set the icon's
//! own colors (Original) or the colors of the look that half shows (Follow the look, where its
//! style gives the icon any). Only Done keeps what was set; Cancel, Escape once the picker is closed,
//! ⌘W, the window closing and going elsewhere in Settings put back what the sheet opened on,
//! writing nothing; so does quitting.

use std::collections::BTreeSet;

use rune::TextEdit;

use super::{Over, SettingsSheet, SettingsWindow, Side, follow_focus, space_on};
use crate::changes::Was;
use crate::style::icon::{AnyFamily, IconSettings, Tint, family_of, find};
use crate::style::oklab::{Gamut, Okhsl};
use crate::style::setting::{Rgb, Space};
use crate::style::theme::Appearance;
use crate::ui::Pick;

/// The sheet, while it's open.
pub struct Customize {
    /// The id of the icon family whose settings it shows.
    pub family: &'static str,
    /// The settings as it opened, which Cancel puts back.
    pub opened: IconSettings,
    pub picker: Option<TintPicker>,
    /// The rows shown split, a swatch in each half's column, though both hold the same color:
    /// split by hand, or set in one column since it opened, as the editor's
    /// ([`super::Editor::split`]). A row whose colors differ shows split anyway. Not kept: it
    /// goes with the sheet.
    pub split: BTreeSet<&'static str>,
    /// Restore Defaults' pull-down is open, while the halves show another icon each.
    pub menu: bool,
}

/// A color setting's picker, open beside the swatch of `key` on `side`: both halves', while its row
/// is joined.
pub struct TintPicker {
    pub half: Side,
    pub key: &'static str,
    /// Where its markers are.
    pub at: Okhsl,
    /// The gamut it's measured against: the screen's ([`SettingsWindow::screen`]).
    pub gamut: Gamut,
    /// The space its hex field is in, as the editor's picker's ([`super::ColorPicker::space`]).
    pub space: Space,
    /// Its hex field: the color shown, or what's typed over it until it's applied.
    pub field: TextEdit,
    /// The icons' settings as a drag began: the drag is one step of Undo, from these, and one
    /// called off puts them back.
    drag: Option<IconSettings>,
}

/// The family of the icon each Appearance shows, Light's first: what Edit… edits.
pub fn customizable(icon: &super::AppIcon) -> Option<&'static dyn AnyFamily> {
    let [dark, light] = icon.sides()?;
    [light, dark].iter().find_map(|id| family_of(id))
}

/// The icon of `family` that `half` draws in the sheet: the one it shows, or, where that's of no such family, the other
/// half's.
pub fn icon_in(s: &SettingsWindow, family: &dyn AnyFamily, half: Appearance) -> Option<&'static str> {
    let [dark, light] = s.app_icon.sides()?;
    let sides = if half == Appearance::Dark { [dark, light] } else { [light, dark] };
    sides.iter().find_map(|id| family.icons().iter().copied().find(|icon| icon == id))
}

/// The color the setting `key` of `family` comes to in `half`, as its swatch shows it.
pub fn shown(s: &SettingsWindow, family: &str, half: Appearance, key: &str) -> Option<Rgb> {
    let looks = s.looks.borrow();
    let values = s.app_icon.tints.get(family).map(|h| h.get(half).clone()).unwrap_or_default();
    find(family)?.color(key, &values, looks.shown(half), half)
}

/// [`shown`] on `side`: a joined row's is Light's, the same as Dark's.
pub fn shown_on(s: &SettingsWindow, family: &str, side: Side, key: &str) -> Option<Rgb> {
    shown(s, family, side.appearances()[0], key)
}

/// Whether `family` can follow the look `half` shows: its style gives it colors.
pub fn can_follow(s: &SettingsWindow, family: &str, half: Appearance) -> bool {
    find(family).is_some_and(|family| family.can_follow(s.looks.borrow().shown(half)))
}

/// Whether icons of one family are in both halves: only then a row can be joined, as the editor's rows
/// only while one style is in both. With another family's in each, every row is split, with no Join.
pub fn joinable(s: &SettingsWindow) -> bool {
    let of = |icon: &str| family_of(icon).map(|family| family.id());
    s.app_icon.sides().is_some_and(|[dark, light]| of(&dark) == of(&light))
}

/// Whether the row of `key` is joined: one swatch for both halves. One family is in both, the
/// two colors are the same as they show (one following its look is compared as the color it
/// is), and it isn't split by hand ([`Customize::split`]).
pub fn joined(s: &SettingsWindow, open: &Customize, key: &str) -> bool {
    joinable(s)
        && shown(s, open.family, Appearance::Light, key) == shown(s, open.family, Appearance::Dark, key)
        && !open.split.contains(key)
}

/// Edit… pressed: the sheet opens on the icon shown, if it has settings.
pub fn open(s: &mut SettingsWindow) {
    follow_focus(s);
    let Some(family) = customizable(&s.app_icon) else { return };
    super::open_over(s, |s| {
        let opened = s.app_icon.tints.clone();
        // What it sets is shown, and kept once Done.
        s.app_icon.hold_tints();
        Over::Customize(Customize { family: family.id(), opened, picker: None, split: BTreeSet::new(), menu: false })
    });
}

/// The sheet taken off, if it's the one open.
fn take(sheet: &mut SettingsSheet) -> Option<Customize> {
    match sheet.take_over(|over| matches!(over, Over::Customize(_))) {
        Some(Over::Customize(open)) => Some(open),
        Some(Over::Theme(_) | Over::Icons(_)) | None => None,
    }
}

/// Done or Return: it closes, keeping what was set (a hex typed in the picker too). What it
/// changed since it opened is one step of Undo. Settled at once, as the editor's
/// ([`crate::changes::session`]).
pub fn done(s: &mut SettingsWindow) {
    close_picker(s);
    let Some(open) = s.sheet.as_mut().and_then(take) else { return };
    // Done keeps it: written once, now.
    s.app_icon.release_tints();
    let into = (s.app_icon.tints != open.opened).then_some(Was::Tints(open.opened));
    super::sheet_closed(s, into);
}

/// Cancel, or Escape with the picker closed: what it opened on is back, and it closes, none of its
/// steps left for ⌘Z. At once, and nothing later ([`crate::changes::session`]).
pub fn cancel(s: &mut SettingsWindow) {
    let Some(open) = s.sheet.as_mut().and_then(take) else { return };
    s.app_icon.put_tints(open.opened);
    s.app_icon.redraw(&s.looks.borrow());
    s.app_icon.release_tints();
    super::sheet_closed(s, None);
}

/// Escape in the sheet: a hex being typed goes back to the color shown, else the picker closes,
/// else the sheet is cancelled.
pub fn escape(s: &mut SettingsWindow) {
    if escape_picker(s) {
        return;
    }
    cancel(s);
}

fn open_sheet(s: &mut SettingsWindow) -> Option<&mut Customize> {
    s.sheet.as_mut()?.customize_mut()
}

fn picker(s: &SettingsWindow) -> Option<(&'static str, Side, &'static str)> {
    let open = s.sheet.as_ref()?.customize()?;
    open.picker.as_ref().map(|p| (open.family, p.half, p.key))
}

/// A swatch pressed: its picker opens beside it, its hex field focused (another one closes).
pub fn open_picker(s: &mut SettingsWindow, half: Side, key: &'static str) {
    close_picker(s);
    close_menu(s);
    let Some(family) = s.sheet.as_ref().and_then(|sheet| sheet.customize()).map(|c| c.family) else { return };
    let Some(rgb) = shown_on(s, family, half, key) else { return };
    if let Some(wide) = s.window.wide() {
        s.screen = if wide { Gamut::P3 } else { Gamut::Srgb };
    }
    let gamut = s.screen;
    let space = space_on(gamut, rgb);
    let mut field = TextEdit::new(rgb.hex_in(space));
    field.focused = true;
    if let Some(open) = open_sheet(s) {
        open.picker = Some(TintPicker { half, key, at: Okhsl::of_rgb(gamut, rgb), gamut, space, field, drag: None });
    }
}

/// The picker closes (a press outside it, Done): a hex typed in it is applied first.
pub fn close_picker(s: &mut SettingsWindow) {
    if picker(s).is_some() {
        submit_hex(s);
    }
    if let Some(open) = open_sheet(s) {
        open.picker = None;
    }
}

/// Escape in the picker: a hex being typed goes, the color shown again; else it closes. Whether
/// there was a picker to take it.
pub fn escape_picker(s: &mut SettingsWindow) -> bool {
    let Some((family, half, key)) = picker(s) else { return false };
    let shown = shown_on(s, family, half, key);
    let open = open_sheet(s).expect("a picker is open");
    let picker = open.picker.as_mut().expect("a picker is open");
    let shown = shown.map(|rgb| rgb.hex_kept(&picker.field.text, picker.space)).unwrap_or_default();
    if picker.field.text != shown {
        picker.field = TextEdit::new(shown);
        picker.field.focused = true;
    } else {
        open.picker = None;
    }
    true
}

/// `tint` set on the open picker's setting, drawn at once, one step of Undo unless it's part of a
/// drag; its field and markers show the color it comes to.
fn set(s: &mut SettingsWindow, tint: Tint, at: Option<Okhsl>) {
    let Some((family, side, key)) = picker(s) else { return };
    let was = put(s, family, side, key, tint);
    if s.app_icon.tints != was && open_sheet(s).and_then(|o| o.picker.as_ref()).is_some_and(|p| p.drag.is_none()) {
        super::app_changed(s, Was::Tints(was));
    }
    show_color(s, at);
}

/// `tint` set on the setting `key` of `icon` in each half of `side`, drawn at once; the tints as
/// they were. Set in one half's column, its row stays split, as the editor's.
fn put(s: &mut SettingsWindow, family: &'static str, side: Side, key: &'static str, tint: Tint) -> IconSettings {
    let was = s.app_icon.tints.clone();
    for &half in side.appearances() {
        s.app_icon.set_tint(family, half, key, tint);
    }
    s.app_icon.redraw(&s.looks.borrow());
    let changed = s.app_icon.tints != was;
    if let (true, Side::Only(_), Some(open)) = (changed, side, open_sheet(s)) {
        open.split.insert(key);
    }
    was
}

/// A row's Split: a swatch in each half's column from now on. No change to the tints.
pub fn split(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    close_picker(s);
    if let Some(open) = open_sheet(s) {
        open.split.insert(key);
    }
}

/// A row's Join: one swatch for both halves, Light's color copied into Dark where they differ, a
/// change ⌘Z takes back (the editor's rule: a color as it shows, one following its look copied as
/// the color it is; Original, which is the same everywhere, stays Original). With another icon in
/// each half no row has a Join: nothing joins.
pub fn join(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    close_picker(s);
    if !joinable(s) {
        return;
    }
    let Some(family) = s.sheet.as_ref().and_then(|sheet| sheet.customize()).map(|c| c.family) else { return };
    let (Some(light), Some(dark)) = (shown(s, family, Appearance::Light, key), shown(s, family, Appearance::Dark, key)) else { return };
    if light != dark {
        let copy = match s.app_icon.tint(family, Appearance::Light, key) {
            Tint::Original => Tint::Original,
            Tint::Follow | Tint::Color(_) => Tint::Color(light),
        };
        let was = s.app_icon.tints.clone();
        s.app_icon.set_tint(family, Appearance::Dark, key, copy);
        s.app_icon.redraw(&s.looks.borrow());
        if s.app_icon.tints != was {
            super::app_changed(s, Was::Tints(was));
        }
    }
    if let Some(open) = open_sheet(s) {
        open.split.remove(key);
    }
}

/// After an undo: the picker's field and markers show the color its setting came back to.
pub fn refresh(s: &mut SettingsWindow) {
    show_color(s, None);
}

fn show_color(s: &mut SettingsWindow, at: Option<Okhsl>) {
    let Some((family, half, key)) = picker(s) else { return };
    let rgb = shown_on(s, family, half, key);
    if let (Some(picker), Some(rgb)) = (open_sheet(s).and_then(|o| o.picker.as_mut()), rgb) {
        // A pick sets the switch (P3 for a color only P3 has, else sRGB); a typed hex or an undo
        // leaves it where it is.
        picker.at = at.unwrap_or_else(|| Okhsl::of_rgb(picker.gamut, rgb));
        if at.is_some() {
            picker.space = space_on(picker.gamut, rgb);
        }
        let focused = picker.field.focused;
        picker.field = TextEdit::new(rgb.hex_kept(&picker.field.text, picker.space));
        picker.field.focused = focused;
    }
}

/// Original: the icon's own colors in that half.
pub fn original(s: &mut SettingsWindow) {
    set(s, Tint::Original, None);
}

/// Follow the look: the colors of the look that half shows.
pub fn follow(s: &mut SettingsWindow) {
    set(s, Tint::Follow, None);
}

/// A pick in the open picker: the color, set by hand as the pointer goes down and moves; one
/// called off puts back what was there.
pub fn pick(s: &mut SettingsWindow, pick: Pick) {
    if picker(s).is_none() {
        return;
    }
    match pick {
        Pick::Down(at) => {
            let tints = s.app_icon.tints.clone();
            if let Some(picker) = open_sheet(s).and_then(|o| o.picker.as_mut()) {
                picker.drag = Some(tints);
            }
            set(s, Tint::Color(picked(s, at)), Some(at));
        }
        Pick::Move(at) => set(s, Tint::Color(picked(s, at)), Some(at)),
        Pick::Up(at) => {
            set(s, Tint::Color(picked(s, at)), Some(at));
            // The drag ends: what it changed is one step.
            if let Some(was) = open_sheet(s).and_then(|o| o.picker.as_mut()).and_then(|p| p.drag.take())
                && s.app_icon.tints != was
            {
                super::app_changed(s, Was::Tints(was));
            }
        }
        Pick::Cancelled => {
            if let Some(was) = open_sheet(s).and_then(|o| o.picker.as_mut()).and_then(|p| p.drag.take()) {
                s.app_icon.put_tints(was);
                s.app_icon.redraw(&s.looks.borrow());
                refresh(s);
            }
        }
    }
}

/// The color a pick at `at` stores, measured against the open picker's gamut.
fn picked(s: &SettingsWindow, at: Okhsl) -> Rgb {
    let gamut = s.sheet.as_ref().and_then(|sheet| sheet.customize()).and_then(|c| c.picker.as_ref()).map_or(s.screen, |p| p.gamut);
    at.rgb(gamut)
}

/// The `sRGB | P3` switch flipped by hand: the hex typed is read in `space` now, so the color
/// changes and the text doesn't (text that's no hex is left as it is).
pub fn set_space(s: &mut SettingsWindow, space: Space) {
    let Some((family, half, key)) = picker(s) else { return };
    let Some(picker) = open_sheet(s).and_then(|o| o.picker.as_mut()).filter(|p| p.gamut == Gamut::P3 && p.space != space) else { return };
    picker.space = space;
    // Original or Follow stays so: the switch only says how the color's hex is written.
    if !by_hand(s, family, half, key) {
        if let (Some(rgb), Some(picker)) = (shown_on(s, family, half, key), open_sheet(s).and_then(|o| o.picker.as_mut())) {
            // The focus stays where it is: on the switch when an arrow flipped it.
            let focused = picker.field.focused;
            picker.field = TextEdit::new(rgb.hex_in(space));
            picker.field.focused = focused;
        }
        return;
    }
    let Some(picker) = open_sheet(s).and_then(|o| o.picker.as_ref()) else { return };
    if let Some(rgb) = Rgb::parse(&picker.field.text, space) {
        set(s, Tint::Color(rgb), None);
    }
}

/// The window is on a screen of `gamut` now: the open picker is measured against it, its markers
/// where the color it shows sits there and its switch where that leaves it. Nothing stored changes.
pub(super) fn to_screen(s: &mut SettingsWindow, gamut: Gamut) {
    let Some((family, half, key)) = picker(s) else { return };
    let Some(rgb) = shown_on(s, family, half, key) else { return };
    if let Some(picker) = open_sheet(s).and_then(|o| o.picker.as_mut()) {
        picker.gamut = gamut;
        picker.at = Okhsl::of_rgb(gamut, rgb);
        picker.space = space_on(gamut, rgb);
        let focused = picker.field.focused;
        picker.field = TextEdit::new(rgb.hex_in(picker.space));
        picker.field.focused = focused;
    }
}

/// Whether a drag goes in the open picker.
pub(super) fn dragging(s: &SettingsWindow) -> bool {
    s.sheet.as_ref().and_then(|sheet| sheet.customize()?.picker.as_ref()).is_some_and(|picker| picker.drag.is_some())
}

/// Whether a picker is open.
pub(super) fn picking(s: &SettingsWindow) -> bool {
    picker(s).is_some()
}

/// The picker's hex field, for its edits.
pub fn field(s: &mut SettingsWindow) -> &mut TextEdit {
    let sheet = s.sheet.as_mut().expect("the sheet is open");
    match &mut sheet.over {
        Some(Over::Customize(Customize { picker: Some(picker), .. })) => &mut picker.field,
        Some(_) | None => &mut sheet.gone,
    }
}

/// Whether the setting `key` of `half` is set by hand, not Original or Follow.
fn by_hand(s: &SettingsWindow, family: &str, half: Side, key: &str) -> bool {
    matches!(s.app_icon.tint(family, half.appearances()[0], key), Tint::Color(_))
}

/// Return in the hex field, or the picker closing: a hex typed is set by hand; anything else
/// goes back to the color shown.
pub fn submit_hex(s: &mut SettingsWindow) {
    let Some((family, half, key)) = picker(s) else { return };
    let shown = shown_on(s, family, half, key);
    let Some(text) = open_sheet(s).and_then(|o| o.picker.as_ref()).map(|p| p.field.text.clone()) else { return };
    let space = open_sheet(s).and_then(|o| o.picker.as_ref()).map_or(Space::Srgb, |p| p.space);
    // Original or Follow, its hex still as the switch wrote it: nothing was typed.
    let untyped = !by_hand(s, family, half, key) && shown.is_some_and(|rgb| rgb.hex_in(space) == text.trim().to_ascii_lowercase());
    match Rgb::parse(&text, space) {
        Some(rgb) if Some(rgb) != shown && !untyped => set(s, Tint::Color(rgb), None),
        _ => {
            let kept = s.app_icon.tint(family, half.appearances()[0], key);
            set(s, kept, None);
        }
    }
}

/// Restore Defaults' pull-down, opened or closed.
pub fn toggle_menu(s: &mut SettingsWindow) {
    follow_focus(s);
    close_picker(s);
    if let Some(open) = open_sheet(s) {
        open.menu = !open.menu;
    }
}

pub fn close_menu(s: &mut SettingsWindow) {
    if let Some(open) = open_sheet(s) {
        open.menu = false;
    }
}

/// Whether Restore Defaults on `side` has anything to change: a setting of the family in a half
/// there that isn't at its default.
pub fn restorable(s: &SettingsWindow, side: Side) -> bool {
    let Some(family) = s.sheet.as_ref().and_then(|sheet| sheet.customize()).and_then(|c| find(c.family)) else { return false };
    side.appearances().iter().any(|&half| family.rows().iter().any(|row| s.app_icon.tint(family.id(), half, row.key) != row.default))
}

/// Every setting of the family in each half of `side` back to its default (the icon
/// itself stays), a change ⌘Z takes back as one step. Which rows are split stays as it was.
pub fn restore_defaults(s: &mut SettingsWindow, side: Side) {
    follow_focus(s);
    let Some(family) = s.sheet.as_ref().and_then(|sheet| sheet.customize()).and_then(|c| find(c.family)) else { return };
    if let Some(open) = open_sheet(s) {
        // The picker shows what it held, and the pull-down is done with.
        open.picker = None;
        open.menu = false;
    }
    let was = s.app_icon.tints.clone();
    for &half in side.appearances() {
        for row in family.rows() {
            s.app_icon.set_tint(family.id(), half, row.key, row.default);
        }
    }
    s.app_icon.redraw(&s.looks.borrow());
    if s.app_icon.tints != was {
        super::app_changed(s, Was::Tints(was));
    }
}

/// Restore Defaults on `side` of the sheet open, the theme's editor's or Customize's.
pub fn restore_sheet_defaults(s: &mut SettingsWindow, side: Side) {
    if s.sheet.as_ref().is_some_and(|sheet| sheet.customize().is_some()) {
        restore_defaults(s, side);
    } else {
        super::restore_defaults(s, side);
    }
}
