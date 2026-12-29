//! The theme editor (#257): its rows, joined or split by side, the style of each half, each
//! color's field and picker ([`ColorPicker`]), Restore Defaults, and how an edit becomes a step of
//! Undo.

use std::collections::BTreeSet;

use rune::TextEdit;

use crate::changes::{Target, Themes};
use crate::style::oklab::{Gamut, Okhsl};
use crate::style::saved::SavedTheme;
use crate::style::setting::{Kind, Resolved, Rgb, Space, Value};
use crate::style::theme::Appearance;
use crate::style::theme::Theme;
use crate::ui::Pick;

use super::*;

/// One editor's own state, over the theme it edits.
#[derive(Default)]
pub struct Editor {
    /// The rows shown split, a control in each half's column, though both hold the same value
    /// ([`STYLE`] for the Style row): split by hand, or set in one column since it opened. A row
    /// whose values differ (styles, for the Style row) shows split anyway.
    pub split: BTreeSet<&'static str>,
    /// The dropdown open: its row's key ([`STYLE`] for the Style row, else a setting's) and side.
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
    pub picker: Option<ColorPicker>,
}

/// A color's picker, open beside the swatch of the setting `key` on `side`, its hex field that
/// setting's [`ColorField`].
pub struct ColorPicker {
    pub side: Side,
    pub key: &'static str,
    /// Where its markers are: kept, so a hue stays where it was while the color is gray.
    pub at: Okhsl,
    /// The gamut it's measured against: the screen's ([`SettingsWindow::screen`]).
    pub gamut: Gamut,
    /// The space its hex field is in, the `sRGB | P3` switch's: always sRGB on an sRGB screen;
    /// on a wide one it follows a pick (P3 for a color only P3 has) and is the person's to flip.
    pub space: Space,
    /// The note under its row as of the last frame: the sheet scrolls to the swatch once it differs
    /// ([`super::keep_picker_in_sight`]).
    pub(super) note: Option<String>,
    /// The themes as a drag began: the drag is one step of Undo, from these.
    drag: Option<Themes>,
}

/// The sheet over Settings that edits a theme, the current theme or a saved one: its editor.
/// On a saved theme both windows show it while it's open (a preview, never kept); on the Active
/// look, it's the look itself. Cancel puts back what it opened on; Done keeps its changes, as one
/// step of Undo.
pub struct EditSheet {
    pub target: Target,
    pub editor: Editor,
    /// The themes as they were when it opened.
    pub opened: Themes,
    /// The style setting whose control takes the focus, as an undo shows it, and the side it set
    /// ([`focused_side`]).
    pub focus: Option<(&'static str, Side)>,
}

/// Which style halfs a style setting's control sets: both, while they're the same style and the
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

/// The style setting `key`'s value in `theme` on `side` (Light's, for both), as an undo tells it:
/// a choice's label, on or off, a color's hex. Split, the side's in the setting's name
/// ([`style_named`]).
pub fn style_value(theme: &Theme, side: Side, key: &str) -> String {
    let look = theme.get(side.appearances()[0]);
    if key == STYLE {
        return look.style.name().to_owned();
    }
    let Some((setting, value)) = look.settings.iter().find(|(s, _)| s.key == key) else { return String::new() };
    match (&setting.kind, value) {
        (crate::style::setting::Kind::Choice { choices, .. }, Value::Choice(id)) => {
            choices.iter().find(|c| c.id == id).map_or(id, |c| c.label).to_owned()
        }
        (_, Value::Toggle(on)) => if on { "on" } else { "off" }.to_owned(),
        (_, Value::Color(_)) => shown_color(theme, side, key).map(Rgb::text).unwrap_or_default(),
        (_, Value::Choice(id)) => id.to_owned(),
    }
}

/// A style setting `label`, as an undo set on `side` tells it: "Tone"; split, "Tone (Light)".
pub fn style_named(label: &str, side: Side) -> String {
    match side {
        Side::Both => label.to_owned(),
        Side::Only(appearance) => display::settings::style_named(label, appearance.label()),
    }
}

/// Sets the style setting `key` to `value` in the style halfs of `side` of what the sheet edits,
/// each of whose style has it: the current theme (rebuilding the look of each half it changes, kept,
/// and showing the App icon the looks now give) or a saved theme (kept, and shown in its preview).
/// Set in one half's column, its row stays split.
pub fn set_style(s: &mut SettingsWindow, side: Side, key: &'static str, value: Value) {
    follow_focus(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    change_style(s, target, side, key, value);
}

/// `theme` with the style setting `key` set to `value` in `side`'s halves.
pub fn with_style_value(mut theme: Theme, side: Side, key: &'static str, value: Value) -> Theme {
    for &appearance in side.appearances() {
        theme.get_mut(appearance).settings.set(key, value);
    }
    theme
}

/// `theme` with the style `id` in `side`'s halves: each half that shows another style starts at
/// that style's settings as a fresh install has them for that half (its defaults where a fresh
/// install's half is another style).
pub fn with_style(mut theme: Theme, side: Side, id: &str) -> Theme {
    let Some(style) = crate::style::find(id) else { return theme };
    let fresh = Theme::fresh();
    for &appearance in side.appearances() {
        if theme.get(appearance).style.id() == style.id() {
            continue;
        }
        *theme.get_mut(appearance) = crate::style::ThemeHalf { style, settings: default_settings(&fresh, appearance, style) };
    }
    theme
}

fn change_style(s: &mut SettingsWindow, target: Target, side: Side, key: &'static str, value: Value) {
    let was = Themes::of(&s.looks.borrow(), &s.saved);
    let Some(mut theme) = was.get(&target).cloned() else { return };
    let label = side.appearances().iter().find_map(|a| theme.get(*a).settings.iter().find(|(st, _)| st.key == key)).map(|(st, _)| st.label);
    theme = with_style_value(theme, side, key, value);
    keep_edited(s, &target, theme);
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

/// The looks may have changed: the App icon follows the current theme, the color fields show what
/// they hold, and a saved theme's sheet shows it over both windows. The main window draws in them
/// once it runs what's posted with the change: the change itself, for the undo list, or what its
/// undo went back to, for the status bar.
pub(super) fn looks_changed(s: &mut SettingsWindow) {
    let icons = s.looks.borrow().app_icons();
    s.app_icon.follow(icons);
    s.app_icon.redraw(&s.looks.borrow());
    themes::preview(s);
    let themes = Themes::of(&s.looks.borrow(), &s.saved);
    if let Some(sheet) = &mut s.sheet {
        let theme = sheet.target().and_then(|t| themes.get(t).cloned());
        if let (Some(editor), Some(theme)) = (sheet.editor_mut(), theme) {
            // Both windows show it by now: its looks are built.
            let looks = s.looks.borrow();
            editor.show_colors(&theme, Appearance::BOTH.map(|a| &looks.shown(a).resolved));
            // A refusal goes with its field: a new one in its place was refused nothing.
            let shown: Vec<Row> = editor.colors.iter().map(|f| Row::Color(f.side, f.key)).collect();
            sheet.refused.retain(|r| !matches!(r.row, Row::Color(..)) || shown.contains(&r.row));
        }
    }
}

/// The key a change of a half's style is undone by, and its name.
pub const STYLE: &str = "theme";
/// `theme` is now what the sheet's `target` holds: the current theme's halves (each look it changes
/// rebuilt and kept), or the saved theme's (kept).
fn keep_edited(s: &mut SettingsWindow, target: &Target, theme: Theme) {
    match target {
        Target::Active => {
            for appearance in Appearance::BOTH {
                s.looks.borrow_mut().set(appearance, theme.get(appearance).clone());
            }
        }
        Target::Saved(name) => {
            let list =
                s.saved.list().iter().map(|p| if p.name == *name { SavedTheme { theme: theme.clone(), ..p.clone() } } else { p.clone() });
            s.saved.set(list.collect());
        }
    }
}

/// After an edit in the sheet: the looks shown again, and, if the themes aren't `was` any
/// more, a change ⌘Z takes back, named `label`.
fn edited(s: &mut SettingsWindow, was: Themes, target: Target, side: Side, key: &'static str, label: &'static str) {
    let changed = Themes::of(&s.looks.borrow(), &s.saved) != was;
    looks_changed(s);
    if changed {
        app_changed(s, crate::changes::Was::Style { key, label, was, target, side });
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

/// A row's Join: one control for both halves, the Light one's value (style, for the Style
/// row, one style in both halves) copied into the Dark one where they differ, a change ⌘Z takes
/// back. With a different style in each half no row has a Join: nothing joins.
pub fn join_row(s: &mut SettingsWindow, key: &'static str) {
    follow_focus(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    let Some(theme) = Themes::of(&s.looks.borrow(), &s.saved).get(&target).cloned() else { return };
    let light = theme.light.style.id();
    match (key, light == theme.dark.style.id()) {
        (_, false) => return,
        (STYLE, true) => {}
        (_, true) => {
            // A color as it shows: one following its base in Light is copied as the color it is.
            let Some(value) = theme.light.settings.get(key).map(|v| v.shown(key, &theme.light.resolved())) else { return };
            if theme.dark.settings.get(key).map(|v| v.shown(key, &theme.dark.resolved())) != Some(value) {
                set_style(s, Side::Only(Appearance::Dark), key, value);
            }
        }
    }
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.split.remove(key);
    }
    looks_changed(s);
}

/// The dropdown of row `key` on `side` (the Style row's, or a setting shown as a dropdown),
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

/// The theme the open sheet edits.
fn sheet_theme(s: &SettingsWindow) -> Option<Theme> {
    let sheet = s.sheet.as_ref()?;
    Themes::of(&s.looks.borrow(), &s.saved).get(sheet.target()?).cloned()
}

/// Whether the color setting `key` on `side` of `theme` is set by hand, not following.
fn set_by_hand(theme: &Theme, side: Side, key: &str) -> bool {
    matches!(theme.get(side.appearances()[0]).settings.get(key), Some(Value::Color(Some(_))))
}

/// What the color setting `key` on `side` of `theme` shows: set by hand, that; else what its
/// style works it out to be.
pub fn shown_color(theme: &Theme, side: Side, key: &str) -> Option<Rgb> {
    let look = theme.get(side.appearances()[0]);
    match look.settings.get(key)? {
        Value::Color(set) => set.or_else(|| look.resolved().color(key)),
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
    if let Some(wide) = s.window.wide() {
        s.screen = if wide { Gamut::P3 } else { Gamut::Srgb };
    }
    let Some(sheet) = &mut s.sheet else { return };
    let Some(theme) = sheet.target().and_then(|t| Themes::of(&s.looks.borrow(), &s.saved).get(t).cloned()) else { return };
    let Some(rgb) = shown_color(&theme, side, key) else { return };
    let note = sheet.refused(Row::Color(side, key)).map(str::to_owned);
    let Some(editor) = sheet.editor_mut() else { return };
    editor.menu = None;
    let space = space_on(s.screen, rgb);
    editor.picker = Some(ColorPicker { side, key, at: Okhsl::of_rgb(s.screen, rgb), gamut: s.screen, space, note, drag: None });
    // The field shows what's stored now, so closing without a change sets nothing by hand.
    if let Some(field) = editor.color_mut(side, key) {
        field.text = TextEdit::new(rgb.hex_in(space));
        field.text.focused = true;
    }
}

/// The picker closes (Escape, a press outside): its hex field is left, so what's typed in it is
/// applied as a field losing the focus applies it.
pub fn close_picker(s: &mut SettingsWindow) {
    let Some(picker) = s.sheet.as_ref().and_then(|sheet| sheet.editor()).and_then(|e| e.picker.as_ref()) else { return };
    let row = Row::Color(picker.side, picker.key);
    if let Some(sheet) = &mut s.sheet {
        let focused = sheet.had_focus.contains(&row) || sheet.field(row).is_some_and(|f| f.focused);
        sheet.had_focus.retain(|r| *r != row);
        if let Some(field) = sheet.field_mut(row) {
            field.focused = false;
        }
        // The picker still open: what's typed is in its switch's space.
        if focused {
            leave(s, row);
        }
    }
    if let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) {
        editor.picker = None;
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
    let now = Themes::of(&s.looks.borrow(), &s.saved);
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
                && let Some(theme) = was.get(&target).cloned()
            {
                keep_edited(s, &target, theme);
                refresh_field(s, side, key);
                looks_changed(s);
            }
        }
    }
}

/// Whether a drag goes in the editor's open picker.
pub(super) fn dragging(s: &SettingsWindow) -> bool {
    s.sheet.as_ref().and_then(|sheet| sheet.editor()?.picker.as_ref()).is_some_and(|picker| picker.drag.is_some())
}

/// The drag the open picker is in the middle of.
fn picker_drag(s: &mut SettingsWindow) -> Option<&mut Option<Themes>> {
    Some(&mut s.sheet.as_mut()?.editor_mut()?.picker.as_mut()?.drag)
}

/// The label of the style setting `key` on `side` of what `themes` hold for `target`.
fn setting_label(themes: &Themes, target: &Target, side: Side, key: &str) -> Option<&'static str> {
    let theme = themes.get(target)?;
    side.appearances().iter().find_map(|a| theme.get(*a).settings.iter().find(|(st, _)| st.key == key)).map(|(st, _)| st.label)
}

/// `at` set by hand as the color of `key` on `side`, shown at once, its field showing its hex; no
/// step of Undo of its own (the drag's is taken as it ends).
fn pick_live(s: &mut SettingsWindow, target: &Target, side: Side, key: &'static str, at: Okhsl) {
    let Some(mut theme) = Themes::of(&s.looks.borrow(), &s.saved).get(target).cloned() else { return };
    let rgb = at.rgb(s.screen);
    for &appearance in side.appearances() {
        theme.get_mut(appearance).settings.set(key, Value::Color(Some(rgb)));
    }
    keep_edited(s, target, theme);
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| r.row != Row::Color(side, key));
        if let Some(editor) = sheet.editor_mut() {
            if let Side::Only(_) = side {
                editor.split.insert(key);
            }
            // A pick sets the switch: P3 for a color only P3 has, else sRGB.
            let mut space = rgb.space();
            if let Some(picker) = editor.picker.as_mut() {
                picker.at = at;
                picker.space = space_on(picker.gamut, rgb);
                space = picker.space;
            }
            if let Some(field) = editor.color_mut(side, key) {
                let focused = field.text.focused;
                field.text = TextEdit::new(rgb.hex_in(space));
                field.text.focused = focused;
            }
        }
    }
    looks_changed(s);
}

/// The field of `key` on `side` shows what's stored again, and the picker's markers with it. Text
/// that reads as that color in the switch's space stays, and the switch with it.
fn refresh_field(s: &mut SettingsWindow, side: Side, key: &'static str) {
    let screen = s.screen;
    let Some(sheet) = &mut s.sheet else { return };
    let Some(theme) = sheet.target().and_then(|t| Themes::of(&s.looks.borrow(), &s.saved).get(t).cloned()) else { return };
    let Some(rgb) = shown_color(&theme, side, key) else { return };
    sheet.refused.retain(|r| r.row != Row::Color(side, key));
    let Some(editor) = sheet.editor_mut() else { return };
    let text = editor.color(side, key).map(|f| f.text.text.clone());
    let mut space = rgb.space();
    if let Some(picker) = editor.picker.as_mut().filter(|p| p.side == side && p.key == key) {
        picker.at = Okhsl::of_rgb(screen, rgb);
        if text.as_deref().and_then(|t| Rgb::parse(t, picker.space)) != Some(rgb) {
            picker.space = space_on(picker.gamut, rgb);
        }
        space = picker.space;
    }
    if let Some(field) = editor.color_mut(side, key) {
        let focused = field.text.focused;
        field.text = TextEdit::new(rgb.hex_kept(&field.text.text, space));
        field.text.focused = focused;
    }
}

/// The open picker follows the screen the window is on, as the window says it: the picker redraws
/// when the window moves to a screen of another gamut. Whether it changed.
pub fn follow_screen(s: &mut SettingsWindow) -> bool {
    let open = s.sheet.as_ref().and_then(|sheet| sheet.editor()).is_some_and(|e| e.picker.is_some()) || super::customize::picking(s);
    match s.window.wide().filter(|_| open) {
        Some(wide) => to_screen(s, if wide { Gamut::P3 } else { Gamut::Srgb }),
        None => false,
    }
}

/// The window is on a screen of `gamut` now (it moved, or the screen changed): the open picker is
/// measured against it, its markers where the color it shows sits there. Nothing stored changes:
/// a P3 color kept on an sRGB screen stays P3 until a pick there. Whether it changed.
pub fn to_screen(s: &mut SettingsWindow, gamut: Gamut) -> bool {
    if s.screen == gamut {
        return false;
    }
    s.screen = gamut;
    super::customize::to_screen(s, gamut);
    let Some(sheet) = &mut s.sheet else { return true };
    let Some(theme) = sheet.target().and_then(|t| Themes::of(&s.looks.borrow(), &s.saved).get(t).cloned()) else { return true };
    let Some(editor) = sheet.editor_mut() else { return true };
    if let Some(picker) = editor.picker.as_mut()
        && let Some(rgb) = shown_color(&theme, picker.side, picker.key)
    {
        picker.at = Okhsl::of_rgb(gamut, rgb);
        picker.gamut = gamut;
        picker.space = space_on(gamut, rgb);
        let (side, key, space) = (picker.side, picker.key, picker.space);
        if let Some(field) = editor.color_mut(side, key) {
            let focused = field.text.focused;
            field.text = TextEdit::new(rgb.hex_in(space));
            field.text.focused = focused;
        }
    }
    true
}

/// The space the hex field of `rgb` is in on a screen of `gamut`: its own on a wide one, sRGB on
/// an sRGB one, where everything is sRGB.
pub fn space_on(gamut: Gamut, rgb: Rgb) -> Space {
    match gamut {
        Gamut::P3 => rgb.space(),
        Gamut::Srgb => Space::Srgb,
    }
}

/// The `sRGB | P3` switch flipped by hand: the hex typed is read in `space` now, so the color
/// changes and the text doesn't (text that's no hex is left as it is).
pub fn set_space(s: &mut SettingsWindow, space: Space) {
    let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) else { return };
    let Some(picker) = editor.picker.as_mut().filter(|p| p.gamut == Gamut::P3 && p.space != space) else { return };
    picker.space = space;
    let (side, key) = (picker.side, picker.key);
    // A color that follows stays so: the switch only says how its hex is written.
    let followed = sheet_theme(s).filter(|theme| !set_by_hand(theme, side, key)).and_then(|theme| shown_color(&theme, side, key));
    if let Some(rgb) = followed {
        if let Some(field) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()).and_then(|e| e.color_mut(side, key)) {
            let focused = field.text.focused;
            field.text = TextEdit::new(rgb.hex_in(space));
            field.text.focused = focused;
        }
        return;
    }
    let Some(editor) = s.sheet.as_mut().and_then(|sheet| sheet.editor_mut()) else { return };
    let Some(text) = editor.color(side, key).map(|f| f.text.text.clone()) else { return };
    if let Some(rgb) = Rgb::parse(&text, space) {
        apply_color(s, Row::Color(side, key), rgb, &text);
    }
}

/// Follow <Base> on a color set by hand, or Reset on a base: it follows again, a change ⌘Z takes
/// back.
pub fn follow_color(s: &mut SettingsWindow, side: Side, key: &'static str) {
    set_style(s, side, key, Value::Color(None));
}

/// What a color setting's button says: "Follow <Base>" for one that follows a base, "Reset" for
/// one that's the style's own.
pub fn follow_label(setting: &crate::style::setting::Setting, of: &[crate::style::setting::Setting]) -> String {
    match setting.kind {
        Kind::Color { follows: Some(base) } => {
            format!("Follow {}", of.iter().find(|s| s.key == base).map_or(base, |s| s.label))
        }
        Kind::Color { follows: None } | Kind::Toggle { .. } | Kind::Choice { .. } => "Reset".to_owned(),
    }
}

/// The style `id` chosen in the Style dropdown of `side`: each of its halves that shows another
/// style starts at that style's settings as a fresh install has them for that half (its defaults
/// where a fresh install's half is another style), a change ⌘Z takes back. Chosen for one half
/// alone, the Style row stays split.
pub fn choose_style(s: &mut SettingsWindow, side: Side, id: &str) {
    follow_focus(s);
    close_menu(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    change_style_id(s, target, side, id);
}

fn change_style_id(s: &mut SettingsWindow, target: Target, side: Side, id: &str) {
    if crate::style::find(id).is_none() {
        return;
    }
    let was = Themes::of(&s.looks.borrow(), &s.saved);
    let Some(theme) = was.get(&target).cloned() else { return };
    let theme = with_style(theme, side, id);
    keep_edited(s, &target, theme);
    if let (Side::Only(_), Some(editor)) = (side, s.sheet.as_mut().and_then(|sheet| sheet.editor_mut())) {
        editor.split.insert(STYLE);
    }
    edited(s, was, target, side, STYLE, display::settings::style());
}

/// `style`'s settings as a fresh install has them for `appearance`: its default look's where that
/// half shows `style`, else the style's defaults.
fn default_settings(fresh: &Theme, appearance: Appearance, style: &'static dyn crate::style::AppStyle) -> crate::style::setting::Values {
    match fresh.get(appearance) {
        look if look.style.id() == style.id() => look.settings.clone(),
        _ => crate::style::setting::Values::defaults(style.settings()),
    }
}

/// The key a Restore Defaults is undone by, and its name.
pub const RESTORE: &str = "restore";
/// Whether Restore Defaults on `side` has anything to change in `theme`: a setting of a half
/// there that isn't at its style's default.
pub fn restorable(theme: &Theme, side: Side) -> bool {
    let fresh = Theme::fresh();
    side.appearances().iter().any(|&a| {
        let look = theme.get(a);
        look.settings != default_settings(&fresh, a, look.style)
    })
}

/// Every setting of the style in each half of `side` back to its default, whatever the style (the
/// style itself stays), a change ⌘Z takes back as one step. Which rows are split stays as it was.
pub fn restore_defaults(s: &mut SettingsWindow, side: Side) {
    follow_focus(s);
    close_menu(s);
    let Some(target) = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned()) else { return };
    let was = Themes::of(&s.looks.borrow(), &s.saved);
    let Some(mut theme) = was.get(&target).cloned() else { return };
    let fresh = Theme::fresh();
    for &appearance in side.appearances() {
        let look = theme.get_mut(appearance);
        look.settings = default_settings(&fresh, appearance, look.style);
    }
    keep_edited(s, &target, theme);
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

    /// A field for each color the sheet shows of `theme`, by its side: one still shown and being
    /// typed in keeps its text, any other shows the color it holds now; each still shown keeps its
    /// refusal. `resolved`: what its halves' settings come to, Light's first.
    fn show_colors(&mut self, theme: &Theme, resolved: [&Resolved; 2]) {
        let mut fields = Vec::new();
        for (side, setting, value) in style_rows(theme, resolved, self).controls() {
            let Value::Color(set) = value else { continue };
            let picker = &self.picker;
            let hex = |held: &str| {
                set.or_else(|| resolved[usize::from(side == Side::Only(Appearance::Dark))].color(setting.key))
                    .map(|rgb| {
                        let open = picker.as_ref().filter(|p| p.side == side && p.key == setting.key);
                        rgb.hex_kept(held, open.map_or(rgb.space(), |p| p.space))
                    })
                    .unwrap_or_default()
            };
            // One being typed in keeps its text; any other shows what's stored now, which a color
            // that follows changes with its Tone or its base.
            let field = match self.colors.iter().position(|f| f.side == side && f.key == setting.key) {
                Some(i) if self.colors[i].text.focused => self.colors.swap_remove(i),
                Some(i) => {
                    let field = self.colors.swap_remove(i);
                    ColorField { text: TextEdit::new(hex(&field.text.text)), ..field }
                }
                None => ColorField { side, key: setting.key, text: TextEdit::new(hex("")) },
            };
            fields.push(field);
        }
        self.colors = fields;
    }
}

/// A style setting with its value, in one half.
pub type Held = (&'static crate::style::setting::Setting, Value);

/// What the editor sheet shows of a theme, in two columns, ☀ Light and ☾ Dark.
pub enum StyleRows {
    /// One style in both halves: its Style row joined (one dropdown) unless split by hand, and a
    /// row for each of its settings, each joined (one control for both) while its two values
    /// agree and it isn't split by hand, else split (one in each column).
    Same { style_joined: bool, rows: Vec<StyleRow> },
    /// A style in each half: two lists that share no rows, each its half's Style then its own
    /// style's settings.
    Apart { light: Vec<Held>, dark: Vec<Held> },
}

/// A setting's row, with one style in both halves.
pub struct StyleRow {
    pub setting: &'static crate::style::setting::Setting,
    pub light: Value,
    pub dark: Value,
    pub joined: bool,
}

impl StyleRows {
    /// Every control it shows, by the side it sets: one for both of a joined row, one for each
    /// half of a split one, and each column's own.
    pub fn controls(&self) -> Vec<(Side, &'static crate::style::setting::Setting, Value)> {
        let (light, dark) = (Side::Only(Appearance::Light), Side::Only(Appearance::Dark));
        match self {
            StyleRows::Same { rows, .. } => rows
                .iter()
                .flat_map(|r| match r.joined {
                    true => vec![(Side::Both, r.setting, r.light)],
                    false => vec![(light, r.setting, r.light), (dark, r.setting, r.dark)],
                })
                .collect(),
            StyleRows::Apart { light: l, dark: d } => {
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

/// What the editor sheet shows of `theme` ([`StyleRows`]). `resolved`: what its halves' settings come to
/// ([`Theme::resolved`]), Light's first.
pub fn style_rows(theme: &Theme, [lr, dr]: [&Resolved; 2], editor: &Editor) -> StyleRows {
    let (light, dark) = (&theme.light, &theme.dark);
    if light.style.id() != dark.style.id() {
        return StyleRows::Apart { light: light.settings.iter().collect(), dark: dark.settings.iter().collect() };
    }
    // A color compares as it shows: two following their bases are apart if they come to two colors.
    let rows = light.settings.iter().zip(dark.settings.iter()).map(|((setting, l), (_, d))| StyleRow {
        setting,
        light: l,
        dark: d,
        joined: l.shown(setting.key, lr) == d.shown(setting.key, dr) && !editor.split.contains(setting.key),
    });
    StyleRows::Same { style_joined: !editor.split.contains(STYLE), rows: rows.collect() }
}
