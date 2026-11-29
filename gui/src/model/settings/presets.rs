//! The Look Presets' controls (#228), in the Appearance tab: a saved preset's ◐ chip applies both
//! halves to the Active look, its ☀ or ☾ chip one; Edit… opens a Look Preset, the Active look's or
//! a saved one, in a sheet over Settings. The sheet on a saved preset edits it, and while it's open
//! both windows show it (a preview, never kept); on the Active look, it edits the real settings.
//! Delete drops a saved preset; Save as… saves the Active look under a new name, or, asked first,
//! over the saved preset that has it (Replace). Each that changes something is one step of Undo,
//! which puts the Active look and the saved presets back as they were.

use rune::{TextEdit, Tx};

use super::{Chip, EditSheet, Over, Row, SaveAs, SettingsWindow, Side, Tab, app_changed, follow_focus, leave, looks_changed};
use crate::changes::{PresetChange, PresetVerb, Presets, Target, Was};
use crate::theme::preset::Appearance;
use crate::theme::saved::{Name, NameProblem, SavedPreset};
use client::display;

/// The saved presets' name in `gui.json`, and the key of their section.
pub const SETTING: &str = crate::theme::saved::SETTING;

/// The key of the Replace that Save as… asks with, which takes the focus as it's asked.
pub const REPLACE: &str = "save-as-replace";

/// Applies the saved preset `i` to the Active look: both halves, or `half` alone.
pub fn apply(s: &mut SettingsWindow, i: usize, half: Option<Appearance>) {
    follow_focus(s);
    let Some(saved) = s.saved.list().get(i).cloned() else { return };
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let halves = match half {
        Some(half) => vec![half],
        None => Appearance::BOTH.to_vec(),
    };
    for appearance in halves {
        s.looks.borrow_mut().set(appearance, saved.preset.get(appearance).clone());
    }
    changed(s, was, PresetVerb::Apply(half), saved.name);
}

/// [`apply`] for the saved preset named `name`, if it's still there.
pub fn apply_named(s: &mut SettingsWindow, name: &Name, half: Option<Appearance>) {
    if let Some(i) = s.saved.list().iter().position(|p| p.name == *name) {
        apply(s, i, half);
    }
}

/// Drops the saved preset `i`.
pub fn delete(s: &mut SettingsWindow, i: usize) {
    follow_focus(s);
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let Some(saved) = was.saved.get(i).cloned() else { return };
    let mut list = was.saved.clone();
    list.remove(i);
    s.saved.set(list);
    changed(s, was, PresetVerb::Delete, saved.name);
}

/// Save as…: its field, empty and focused.
pub fn save_as(s: &mut SettingsWindow) {
    follow_focus(s);
    let Some(sheet) = &mut s.sheet else { return };
    let mut name = TextEdit::new("");
    name.focused = true;
    sheet.save_as = Some(SaveAs { name, replace: None });
    sheet.refused.retain(|r| r.row != Row::PresetName);
}

/// Return in Save as…'s field, or its Save: the Active look saved under the name typed, last; a
/// name a saved preset has asks whether to replace it, and a blank one is refused under the field.
pub fn save(s: &mut SettingsWindow, tx: &mut Tx) {
    follow_focus(s);
    let Some(sheet) = &mut s.sheet else { return };
    let Some(text) = sheet.save_as.as_ref().map(|a| a.name.text.clone()) else { return };
    match s.saved.new_name(&text) {
        Err(NameProblem::Blank) => sheet.refuse(Row::PresetName, display::preset_name_blank()),
        // The question's Replace takes the focus.
        Err(NameProblem::Taken(name)) => {
            if let Some(save_as) = &mut sheet.save_as {
                save_as.replace = Some(name);
                save_as.name.focused = false;
            }
            // Its Replace takes the focus, until something else asks for it.
            sheet.focus = Some(REPLACE);
            tx.blur();
        }
        Ok(name) => {
            sheet.save_as = None;
            sheet.refused.retain(|r| r.row != Row::PresetName);
            let was = Presets::of(&s.looks.borrow(), &s.saved);
            let mut list = was.saved.clone();
            list.push(SavedPreset { name: name.clone(), preset: was.active.clone() });
            s.saved.set(list);
            changed(s, was, PresetVerb::Save, name);
        }
    }
}

/// Replace, asked by Save as…: the Active look saved over the saved preset with its name, in its
/// place; or, gone meanwhile (an undo took it), saved under the name, last.
pub fn replace(s: &mut SettingsWindow) {
    follow_focus(s);
    let Some(sheet) = &mut s.sheet else { return };
    let Some(name) = sheet.save_as.take().and_then(|a| a.replace) else { return };
    let was = Presets::of(&s.looks.borrow(), &s.saved);
    let mut list = was.saved.clone();
    let verb = match list.iter_mut().find(|p| p.name == name) {
        Some(saved) => {
            saved.preset = was.active.clone();
            PresetVerb::Replace
        }
        None => {
            list.push(SavedPreset { name: name.clone(), preset: was.active.clone() });
            PresetVerb::Save
        }
    };
    s.saved.set(list);
    changed(s, was, verb, name);
}

/// Cancel, asked by Save as…: back to the name, to change it.
pub fn cancel_replace(s: &mut SettingsWindow) {
    follow_focus(s);
    if let Some(save_as) = s.sheet.as_mut().and_then(|sheet| sheet.save_as.as_mut()) {
        save_as.replace = None;
        save_as.name.focused = true;
    }
}

/// A change ⌘Z takes back, if it changed something: the Look Presets were `was`.
fn changed(s: &mut SettingsWindow, was: Presets, verb: PresetVerb, name: Name) {
    looks_changed(s);
    if Presets::of(&s.looks.borrow(), &s.saved) != was {
        app_changed(s, Was::Presets(was, PresetChange { verb, name }));
    }
}

/// Edit… on the saved preset `i`: its sheet over Settings, shown in both windows while it's open.
pub fn edit(s: &mut SettingsWindow, i: usize) {
    follow_focus(s);
    let Some(name) = s.saved.list().get(i).map(|p| p.name.clone()) else { return };
    open_sheet(s, Target::Saved(name));
}

/// Edit… on the Active look: its sheet over Settings; its edits are the real settings.
pub fn edit_active(s: &mut SettingsWindow) {
    follow_focus(s);
    open_sheet(s, Target::Active);
}

/// The sheet of `target`, unless it's open on it already (one open on another is cancelled):
/// its changes are its own from now on, for ⌘Z, until it closes.
fn open_sheet(s: &mut SettingsWindow, target: Target) {
    let Some(sheet) = &mut s.sheet else { return };
    // Save as… ends first, as Escape in it would: only the editor is open.
    sheet.save_as = None;
    sheet.refused.retain(|r| r.row != Row::PresetName);
    if sheet.target() == Some(&target) {
        return;
    }
    // One open is ended first, as Cancel ends it: only Done keeps. Its Look Presets are put back
    // then, so this sheet opens on what they go back to.
    super::open_over(s, |s| {
        let opened = Presets::of(&s.looks.borrow(), &s.saved);
        // What it changes is shown, and kept once Done.
        s.looks.borrow_mut().hold();
        s.saved.hold();
        Over::Look(EditSheet { target, editor: Default::default(), opened, focus: None })
    });
    looks_changed(s);
}

/// Cancel, Escape, ⌘W, going elsewhere in Settings or the window closing: the sheet closes, the
/// Look Presets back as they were when it opened, what's typed in it dropped, and none of its
/// changes left for ⌘Z.
pub fn cancel(s: &mut SettingsWindow) {
    let Some(sheet) = s.sheet.as_mut() else { return };
    let Some(Over::Look(edit)) = sheet.take_over(|over| matches!(over, Over::Look(_))) else { return };
    sheet.had_focus.retain(|row| !matches!(row, Row::Color(..)));
    sheet.refused.retain(|r| !matches!(r.row, Row::Color(..)));
    preview(s);
    let EditSheet { target, opened, .. } = edit;
    // Put back at once: a sheet that opens in its place (going elsewhere) opens on it, and what's
    // done in it is done to it.
    if Presets::of(&s.looks.borrow(), &s.saved) != opened {
        super::restore(s, opened.clone());
    }
    // And again once a ⌘Z pressed just before has taken its step, which would otherwise come last:
    // its undo shows its setting in a sheet on this one's preset, opened on what the undo put back.
    // That sheet takes this one's opening state as its own, and shows it: its fields, the one the
    // undo focused too, and its picker closed. A sheet open on another preset opened on what was
    // put back here at once, and what's done in it since is its own.
    super::end_sheet(s, move |s| {
        let open = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned());
        if open.as_ref().is_none_or(|open| *open == target) {
            if Presets::of(&s.looks.borrow(), &s.saved) != opened {
                super::restore(s, opened.clone());
            }
            if let Some(open) = s.sheet.as_mut().and_then(|sheet| sheet.edit_mut()) {
                open.opened = opened;
            }
        }
        s.looks.borrow_mut().release();
        s.saved.release();
        None
    });
}

/// Done: the sheet closes keeping its changes, the only way it does: the field being edited in it
/// applied first, then the preview goes. What changed in it since it opened is one step of Undo.
pub fn close(s: &mut SettingsWindow) {
    let Some(sheet) = &mut s.sheet else { return };
    if sheet.edit().is_none() {
        return;
    }
    let rows: Vec<Row> = sheet
        .text_rows()
        .into_iter()
        .filter(|row| matches!(row, Row::Color(..)))
        .filter(|&row| sheet.had_focus.contains(&row) || sheet.field(row).is_some_and(|f| f.focused))
        .collect();
    sheet.had_focus.retain(|row| !matches!(row, Row::Color(..)));
    for row in rows {
        if let Some(field) = s.sheet.as_mut().and_then(|sheet| sheet.field_mut(row)) {
            field.focused = false;
        }
        leave(s, row);
    }
    let Some(Over::Look(edit)) = s.sheet.as_mut().and_then(|sheet| sheet.take_over(|over| matches!(over, Over::Look(_)))) else {
        return;
    };
    if let Some(sheet) = &mut s.sheet {
        sheet.refused.retain(|r| !matches!(r.row, Row::Color(..)));
    }
    preview(s);
    // What's left of the visit once a ⌘Z pressed just before has taken its step.
    super::end_sheet(s, move |s| {
        // Done keeps it: written once.
        s.looks.borrow_mut().release();
        s.saved.release();
        (Presets::of(&s.looks.borrow(), &s.saved) != edit.opened).then_some(Was::Edit(edit.opened, edit.target))
    });
}

/// Both windows show the saved preset the sheet's open on, or, without one (closed, or on the
/// Active look, which is shown as it is), the Active look.
pub fn preview(s: &mut SettingsWindow) {
    let target = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned());
    let shown = match target {
        Some(Target::Saved(name)) => s.saved.get(&name).map(|p| p.preset.clone()),
        Some(Target::Active) | None => None,
    };
    if s.looks.borrow().previewed() == shown.as_ref() {
        return;
    }
    s.looks.borrow_mut().preview(shown.as_ref());
    // The main window draws it once it runs what's posted.
    s.main.post(|_, _| {});
}

/// After an undo, the theme setting `key` of `target` set on `side`, in its sheet (opened, and
/// Settings with it, if closed), its row joined or split as it was set, its control focused: a color's
/// field through its text, any other as the sheet's first in the Tab order.
pub fn show_setting(s: &mut SettingsWindow, target: Target, key: &'static str, side: Side, tx: &mut Tx) {
    if s.sheet.is_none() {
        super::open(s);
    }
    s.window.raise();
    let Some(sheet) = &mut s.sheet else { return };
    sheet.tab = Tab::Appearance;
    super::close_icons(s);
    open_sheet(s, target);
    let Some(edit) = s.sheet.as_mut().and_then(|sheet| sheet.edit_mut()) else { return };
    edit.focus = None;
    edit.editor.menu = None;
    // Its row as it was set: joined, or split.
    match (side, key) {
        (_, super::RESTORE) => false,
        (Side::Both, _) => edit.editor.split.remove(key),
        (Side::Only(_), _) => edit.editor.split.insert(key),
    };
    looks_changed(s);
    let Some(edit) = s.sheet.as_mut().and_then(|sheet| sheet.edit_mut()) else { return };
    for field in &mut edit.editor.colors {
        field.text.focused = false;
    }
    let at = edit.editor.colors.iter().position(|f| f.key == key && f.side == side);
    let at = at.or_else(|| edit.editor.colors.iter().position(|f| f.key == key));
    match at.map(|i| &mut edit.editor.colors[i]) {
        // A color's control is its picker, which opens on it, in its section opened.
        Some(field) => {
            field.text.focused = true;
            // Its text selected, to be typed over.
            let len = field.text.text.len();
            field.text.set_selection(0, len);
            let side = field.side;
            let section = s
                .looks
                .borrow()
                .preset()
                .get(side.appearances()[0])
                .settings
                .iter()
                .find(|(st, _)| st.key == key)
                .and_then(|(st, _)| st.section);
            let section = section.or_else(|| {
                s.saved
                    .list()
                    .iter()
                    .find_map(|p| p.preset.get(side.appearances()[0]).settings.iter().find(|(st, _)| st.key == key))
                    .and_then(|(st, _)| st.section)
            });
            super::open_picker(s, side, key);
            if let (Some(section), Some(editor)) = (section, s.sheet.as_mut().and_then(|sheet| sheet.editor_mut())) {
                editor.open.insert(section.key);
            }
            // The picker opens beside its swatch: the sheet scrolls to it, wherever it was left,
            // or the picker would open out of sight (#539).
            tx.scroll_into_view(format!("edit-{key}-{}-swatch", side.key()));
        }
        None => {
            edit.focus = Some((key, side));
            tx.blur();
            if key == super::RESTORE {
                tx.focus("edit-restore", true);
            }
            if std::mem::take(&mut edit.editor.refocus) {
                refocus(s, key, side, tx);
            }
            // The control itself takes the focus, once it's shown: not the first of the sheet's
            // Tab order, which `edit.focus` makes it as the sheet opens.
            if let Some(control) = control_of(s, key, side) {
                tx.focus_when_shown(control, true);
            }
        }
    }
}

/// The key of the control of `key` that shows a change on `side`, in the sheet that's open:
/// the one for both, if the row is joined; else that side's.
fn control_of(s: &SettingsWindow, key: &str, side: Side) -> Option<String> {
    let presets = Presets::of(&s.looks.borrow(), &s.saved);
    let edit = s.sheet.as_ref().and_then(|sheet| sheet.edit())?;
    let preset = presets.get(&edit.target)?;
    let controls = super::theme_rows(preset, &edit.editor).controls();
    let sides: Vec<Side> = controls.into_iter().filter(|(_, setting, _)| setting.key == key).map(|(at, ..)| at).collect();
    super::focused_side(&sides, side).map(|at| format!("edit-{key}-{}", at.key()))
}

/// An undo closed the picker: the control of `key` that shows a change on `side` takes the focus
/// by its key, which Rune would otherwise hand back to the picker's swatch.
fn refocus(s: &SettingsWindow, key: &str, side: Side, tx: &mut Tx) {
    if let Some(control) = control_of(s, key, side) {
        tx.focus(control, true);
    }
}

/// After an undo of `change` of the Look Presets, Settings at them with the control that did it
/// focused: the chip an Apply used (◐, ☀ or ☾), or, for a save, a replace or a delete, that
/// preset's ◐; the Active look's Edit… when the preset is gone.
pub fn show_change(s: &mut SettingsWindow, change: &PresetChange, tx: &mut Tx) {
    let half = match change.verb {
        PresetVerb::Apply(half) => half,
        PresetVerb::Save | PresetVerb::Replace | PresetVerb::Delete => None,
    };
    let key = if s.saved.get(&change.name).is_some() { SETTING } else { crate::theme::preset::SETTING };
    super::show(s, key, Some(Chip { name: change.name.clone(), half }), Some(tx));
}
