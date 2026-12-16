//! When a sheet's edits are kept (#470): they're shown as they're made and written to `gui.json`
//! once, by Done. Cancel, Escape, the window closing and the app quitting with the sheet open
//! keep none of them, and nothing else written to `gui.json` meanwhile carries them along.

use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent, Mods};

use super::super::Desk;
use super::customize;
use super::{accent_sheet_keeping, from_the_palette, manifest, press, press_now, select_all, type_into};
use crate::model::settings::{AppIcon, IconChange};
use crate::platform::app_icon::{self, Icons};
use crate::settings::file;
use crate::style::icon::{self, IconSettings, Tint};
use crate::style::setting::Rgb;
use crate::style::theme::{self, Appearance, Looks, Theme};
use crate::windows::Which;

/// Something else's key in `gui.json`, written as the app writes its own.
const OTHER: &str = "recent_folders";

fn gui_json() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gui.json");
    (dir, path)
}

/// The theme's Accent in each half, as `gui.json` holds it.
fn kept_accents(path: &Path) -> Vec<String> {
    let stored: theme::Stored = file::read_at(path, theme::SETTING).expect("kept");
    let json = serde_json::to_value(stored).unwrap();
    ["light", "dark"].map(|half| json[half]["settings"]["accent"].to_string()).to_vec()
}

/// The current theme's sheet open, its Accent kept in `path` as it changes; black in `gui.json`.
fn theme_sheet(path: &Path) -> Desk {
    let at = path.to_owned();
    let mut d = accent_sheet_keeping(move |theme: &Theme| file::keep_at(&at, theme::SETTING, Some(&theme.stored())).unwrap());
    // The App icon has its icons, for the palette's App icon….
    d.settings.state.app_icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), |_| {});
    // What the app started with is in the file, as startup leaves it.
    let looks = d.main.state.looks.borrow();
    file::keep_at(path, theme::SETTING, Some(&looks.theme().stored())).unwrap();
    drop(looks);
    d
}

/// A color typed into the sheet and applied.
fn edit_color(d: &mut Desk) {
    type_into(d, "edit-accent-both", "#3366ff");
    d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    d.settle();
}

/// How many changes ⌘Z has, sessions of open sheets included.
fn steps(d: &Desk) -> usize {
    d.main.state.changes.state.list.len()
}

fn shown_accent(d: &Desk) -> String {
    d.main.state.looks.borrow().theme().light.settings.get("accent").map(|v| format!("{v:?}")).unwrap()
}

#[test]
fn the_theme_sheet_shows_a_color_at_once_and_keeps_it_on_done() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    let before = kept_accents(&path);
    let old = shown_accent(&d);
    edit_color(&mut d);
    assert_ne!(shown_accent(&d), old, "shown");
    assert_eq!(kept_accents(&path), before, "not kept while the sheet is open");
    press(&mut d, "edit-done");
    d.settle();
    assert_ne!(kept_accents(&path), before, "Done keeps it");
}

#[test]
fn the_theme_sheets_cancel_and_escape_keep_nothing() {
    for escape in [false, true] {
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        let before = std::fs::read(&path).unwrap();
        edit_color(&mut d);
        if escape {
            d.settings.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            d.settle();
        } else {
            press(&mut d, "edit-cancel");
            d.settle();
        }
        assert_eq!(std::fs::read(&path).unwrap(), before, "escape {escape}: nothing written");
    }
}

#[test]
fn quitting_with_the_theme_sheet_open_keeps_nothing() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    let before = std::fs::read(&path).unwrap();
    let accents_before = kept_accents(&path);
    edit_color(&mut d);
    // ⌘Q, as the window in front gets it: what's kept is the look from before the sheet opened.
    d.settings.key(super::cmd('q'));
    d.settle();
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing written by the quit");
    drop(d);
    assert_eq!(std::fs::read(&path).unwrap(), before, "nor by the app going");
    // The next launch reads that look back: the sheet's color isn't in it.
    assert_eq!(kept_accents(&path), accents_before, "the look from before");
}

/// How a sheet with a change made ends: Done keeps it as one undo step; Cancel, Escape, ⌘W and the
/// close button put the look back and leave no step.
#[test]
fn the_theme_sheet_leaves_one_undo_step_on_done_and_none_otherwise() {
    for end in ["done", "cancel", "escape", "cmd-w", "close-button"] {
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        let before = std::fs::read(&path).unwrap();
        let old = shown_accent(&d);
        edit_color(&mut d);
        match end {
            "done" => press(&mut d, "edit-done"),
            "cancel" => press(&mut d, "edit-cancel"),
            "escape" => {
                // The color's picker, open, closes first; then the sheet.
                for _ in 0..2 {
                    d.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
                    d.settle();
                }
            }
            "cmd-w" => d.key(super::cmd('w')),
            _ => d.close_button(Which::Settings),
        }
        d.settle();
        if end == "done" {
            assert_ne!(shown_accent(&d), old, "{end}: kept");
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo Edit of the current theme", "{end}: one step");
        } else {
            assert_eq!(shown_accent(&d), old, "{end}: put back");
            assert_eq!(std::fs::read(&path).unwrap(), before, "{end}: nothing written");
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "{end}: no step");
            assert_eq!(steps(&d), 0, "{end}: nothing for ⌘Z");
        }
    }
}

#[test]
fn closing_the_settings_window_with_the_theme_sheet_open_keeps_nothing() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    let before = std::fs::read(&path).unwrap();
    let old = shown_accent(&d);
    edit_color(&mut d);
    d.close_button(Which::Settings);
    d.settle();
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing written");
    assert_eq!(shown_accent(&d), old, "and what it showed is back");
}

#[test]
fn another_write_to_gui_json_while_the_theme_sheet_is_open_carries_none_of_its_edits() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    let before = kept_accents(&path);
    edit_color(&mut d);
    file::keep_at(&path, OTHER, Some(&vec!["/tmp"])).unwrap();
    assert_eq!(kept_accents(&path), before);
    press(&mut d, "edit-done");
    d.settle();
    assert_ne!(kept_accents(&path), before, "Done keeps it");
    assert_eq!(file::read_at::<Vec<String>>(&path, OTHER), Some(vec!["/tmp".to_owned()]), "beside the other key");
}

/// The Customize sheet open, the icons' settings kept in `path` as they change.
fn customize_sheet(path: &Path) -> Desk {
    let (mut d, _) = customize::tab(960.0);
    let at = path.to_owned();
    d.settings.state.app_icon = AppIcon::new(Some(manifest()), None, Looks::default().app_icons(), move |change| {
        if let IconChange::Tints(tints) = change {
            file::keep_at(&at, icon::SETTING, Some(tints)).unwrap();
        }
    });
    d.settle();
    press(&mut d, "app-icon-edit");
    d
}

/// A tile color set in Light.
fn pick(d: &mut Desk) {
    customize::press(d, "customize-tile-light-swatch");
    d.settings.update(|_, _| {});
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_up(x, y);
    d.settle();
    assert!(matches!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), Tint::Color(_)), "shown");
}

fn kept_tints(path: &Path) -> Option<IconSettings> {
    file::read_at(path, icon::SETTING)
}

#[test]
fn the_customize_sheet_keeps_on_done_only() {
    // Done keeps; Cancel, Escape, ⌘W, the window closing and quitting keep nothing, put the icon
    // back and leave no step for ⌘Z.
    for end in ["done", "cancel", "escape", "cmd-w", "window", "quit"] {
        let (_dir, path) = gui_json();
        let mut d = customize_sheet(&path);
        let before = d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile");
        pick(&mut d);
        file::keep_at(&path, OTHER, Some(&vec!["/tmp"])).unwrap();
        assert_eq!(kept_tints(&path), None, "{end}: not kept while the sheet is open, nor by another write");
        match end {
            "done" => customize::press(&mut d, "customize-done"),
            "cancel" => customize::press(&mut d, "customize-cancel"),
            "escape" => {
                // The picker closes first, then the sheet is cancelled.
                d.settings.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
                d.settle();
                d.settings.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            }
            "cmd-w" => d.key(super::cmd('w')),
            "window" => d.close_button(Which::Settings),
            _ => {}
        }
        d.settle();
        let kept = kept_tints(&path);
        if end == "done" {
            assert!(kept.is_some_and(|k| !k.is_empty()), "Done keeps it");
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo App Icon Colors Change", "{end}: one step");
        } else if end != "quit" {
            assert_eq!(kept.filter(|k| !k.is_empty()), None, "{end}: nothing kept");
            assert_eq!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), before, "{end}: the icon as before");
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "{end}: no step");
        } else {
            assert_eq!(kept.filter(|k| !k.is_empty()), None, "{end}: nothing kept");
        }
    }
}

/// Going elsewhere with the Theme sheet open (a tab, App icon…) ends it as Cancel does: the look is
/// back, `gui.json` is as it was, and there's no step for ⌘Z once what opened has closed. Only
/// Done keeps.
#[test]
fn going_elsewhere_with_the_theme_sheet_open_discards_its_changes() {
    for place in ["network", "app icon"] {
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        let before = std::fs::read(&path).unwrap();
        let old = shown_accent(&d);
        edit_color(&mut d);
        assert_ne!(shown_accent(&d), old, "{place}: shown while open");
        from_the_palette(&mut d, place);
        if place == "app icon" {
            // Its sheet is open now, with a session of its own: close it before counting.
            assert!(d.settings.state.sheet.as_ref().is_some_and(|sheet| sheet.icons().is_some()), "{place}: its sheet opened");
            press(&mut d, "icons-done");
        }
        assert_eq!(shown_accent(&d), old, "{place}: the look is back");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{place}: nothing written");
        assert_eq!(steps(&d), 0, "{place}: no step");
    }
}

/// Edit look… from the palette with a saved theme's sheet open ends it as Cancel does and opens the
/// current theme's. Ending that one as well, by Cancel or by Done with nothing changed, leaves the
/// current theme, `gui.json` and the saved theme as they were, and no step but the save's.
#[test]
fn another_sheet_opening_ends_the_theme_sheet_open_and_the_one_that_opens_starts_clean() {
    for done in [false, true] {
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        // Night, saved as a person saves it; its sheet open.
        press(&mut d, "edit-cancel");
        press(&mut d, "save-as-open");
        press(&mut d, "save-as-field");
        d.settings.paste("Night");
        press(&mut d, "save-as-save");
        d.settle();
        let (saved, steps_after_save, file) = (d.settings.state.saved.list().to_vec(), steps(&d), std::fs::read(&path).unwrap());
        assert_eq!(saved.len(), 1, "Night saved");
        let old = shown_accent(&d);
        press(&mut d, "preset-0-edit");
        edit_color(&mut d);
        // Edit… (the current theme's) from the palette.
        from_the_palette(&mut d, "edit");
        let on = d.settings.state.sheet.as_ref().and_then(|sheet| sheet.target().cloned());
        assert_eq!(on, Some(crate::changes::Target::Active), "the current theme's sheet is open");
        assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "Night is as it was");
        press(&mut d, if done { "edit-done" } else { "edit-cancel" });
        d.settle();
        assert_eq!(shown_accent(&d), old, "done {done}: the current theme is as before");
        assert_eq!(std::fs::read(&path).unwrap(), file, "done {done}: nothing written");
        assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "done {done}: Night is as it was");
        assert_eq!(steps(&d), steps_after_save, "done {done}: no step but the save's");
    }
}

/// The same, acting on the sheet that opens before the main window has run a frame since: what's
/// done in it is done to the look as it was before the first sheet opened. Done with nothing
/// changed leaves no step; an edit is kept as it's made, and its ⌘Z takes it back to that look,
/// not to the first sheet's edits; an edit and Done, both before the main window has run a frame,
/// keep the edit as one step.
#[test]
fn the_sheet_that_opens_in_another_ones_place_starts_clean_at_once() {
    for way in ["done", "edit", "edit and done"] {
        let edit = way != "done";
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        press(&mut d, "edit-cancel");
        press(&mut d, "save-as-open");
        press(&mut d, "save-as-field");
        d.settings.paste("Night");
        press(&mut d, "save-as-save");
        d.settle();
        let (saved, steps_after_save, file) = (d.settings.state.saved.list().to_vec(), steps(&d), std::fs::read(&path).unwrap());
        let old = shown_accent(&d);
        press(&mut d, "preset-0-edit");
        edit_color(&mut d);
        // Edit… (the current theme's) from the palette: the main window asks, Settings runs it, and
        // the main window runs nothing Settings posted since.
        d.front(Which::Main);
        d.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
        d.settle();
        for c in "edit".chars() {
            d.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
        }
        d.settle();
        d.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        d.main.frame(super::super::FRAME);
        // Settings alone runs its frames, the sheet laid out; what it posts the main window waits.
        for _ in 0..10 {
            d.settings.frame(super::super::FRAME);
        }
        let on = d.settings.state.sheet.as_ref().and_then(|sheet| sheet.target().cloned());
        assert_eq!(on, Some(crate::changes::Target::Active), "edit {edit}: the current theme's sheet is open");
        assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "edit {edit}: Night is as it was at once");
        if edit {
            // A color typed and applied, in Settings alone.
            press_now(&mut d, "edit-accent-both-swatch");
            for _ in 0..10 {
                d.settings.frame(super::super::FRAME);
            }
            press_now(&mut d, "edit-accent-both");
            d.settings.key(select_all());
            d.settings.paste("#ff0000");
            d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
            // Settings runs its handlers in a frame, after what was posted to it.
            d.settings.frame(super::super::FRAME);
            if way == "edit and done" {
                // The picker closes; then Done, in Settings alone.
                d.settings.update(|s, _| crate::model::settings::close_picker(s));
                d.settings.frame(super::super::FRAME);
                press_now(&mut d, "edit-done");
                d.settings.frame(super::super::FRAME);
                d.settle();
                assert_eq!(shown_accent(&d), "Color(Some(Srgb([255, 0, 0])))", "Done keeps the edit");
                assert_ne!(std::fs::read(&path).unwrap(), file, "in gui.json too");
                assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "Night is as it was");
                assert_eq!(steps(&d), steps_after_save + 1, "one step: the current theme's edit");
                d.settings.key(super::cmd('z'));
                d.settle();
                assert_eq!(shown_accent(&d), old, "⌘Z takes it back to the look before either sheet");
                assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "⌘Z leaves Night as it was");
                continue;
            }
            d.settle();
            assert_eq!(shown_accent(&d), "Color(Some(Srgb([255, 0, 0])))", "the edit is kept as it's made");
            assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "the edit is the current theme's alone");
            d.settings.key(super::cmd('z'));
            d.settle();
            assert_eq!(shown_accent(&d), old, "⌘Z takes it back to the look before either sheet");
            assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "⌘Z leaves Night as it was");
            press(&mut d, "edit-done");
        } else {
            // Done, in Settings alone.
            press_now(&mut d, "edit-done");
            d.settings.frame(super::super::FRAME);
        }
        d.settle();
        assert_eq!(shown_accent(&d), old, "edit {edit}: the current theme is as before");
        assert_eq!(std::fs::read(&path).unwrap(), file, "edit {edit}: nothing written");
        assert_eq!(d.settings.state.saved.list(), saved.as_slice(), "edit {edit}: Night is as it was");
        assert_eq!(steps(&d), steps_after_save, "edit {edit}: no step but the save's");
    }
}

/// ⌘Z and ⌘W pressed before a frame runs: the sheet ends at once, so the ⌘Z, which the main window
/// takes after, undoes nothing and opens no sheet in its place. The look, `gui.json` and the steps
/// are as they were before the sheet opened.
#[test]
fn cmd_z_then_cmd_w_before_the_next_frame_leaves_nothing_of_either_sheet() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    let before = std::fs::read(&path).unwrap();
    let old = shown_accent(&d);
    edit_color(&mut d);
    type_into(&mut d, "edit-accent-both", "#ff0000");
    d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    d.settle();
    d.settings.key(super::cmd('z'));
    d.settings.key(super::cmd('w'));
    // Settings alone: the sheet has ended, the look is back.
    d.settings.frame(super::super::FRAME);
    assert_eq!(shown_accent(&d), old, "the look is as before, at once");
    d.settle();
    assert!(d.settings.state.sheet.as_ref().is_some_and(|sheet| !sheet.over()), "no sheet opens in its place");
    assert_eq!(shown_accent(&d), old, "the look is as before");
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing written");
    assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "no step");
    assert_eq!(steps(&d), 0);
}

/// ⌘W, then Edit… on the same theme, an edit and Done, all before the main window has run a
/// frame: Done keeps that edit, in `gui.json` too, as one step, and nothing of the sheet that was
/// discarded comes back.
#[test]
fn done_in_the_sheet_reopened_before_the_next_frame_keeps_its_edit() {
    for undo_first in [false, true] {
        let (_dir, path) = gui_json();
        let mut d = theme_sheet(&path);
        let (old, kept_before) = (shown_accent(&d), kept_accents(&path));
        edit_color(&mut d);
        if undo_first {
            d.settings.key(super::cmd('z'));
        }
        d.settings.key(super::cmd('w'));
        // Settings alone runs its frames from here; what it posts the main window waits.
        for _ in 0..10 {
            d.settings.frame(super::super::FRAME);
        }
        assert_eq!(shown_accent(&d), old, "undo first {undo_first}: discarded at once");
        press_now(&mut d, "active-edit");
        for _ in 0..10 {
            d.settings.frame(super::super::FRAME);
        }
        press_now(&mut d, "edit-accent-both-swatch");
        for _ in 0..10 {
            d.settings.frame(super::super::FRAME);
        }
        press_now(&mut d, "edit-accent-both");
        d.settings.key(select_all());
        d.settings.paste("#ff0000");
        d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        d.settings.frame(super::super::FRAME);
        d.settings.update(|s, _| crate::model::settings::close_picker(s));
        d.settings.frame(super::super::FRAME);
        press_now(&mut d, "edit-done");
        d.settings.frame(super::super::FRAME);
        d.settle();
        assert_eq!(shown_accent(&d), "Color(Some(Srgb([255, 0, 0])))", "undo first {undo_first}: Done keeps the edit");
        assert_ne!(kept_accents(&path), kept_before, "undo first {undo_first}: in gui.json too");
        assert_eq!(steps(&d), 1, "undo first {undo_first}: one step");
        assert_eq!(crate::changes::menu_title(&d.main.state), "Undo Edit of the current theme");
        d.settings.key(super::cmd('z'));
        d.settle();
        assert_eq!(shown_accent(&d), old, "undo first {undo_first}: ⌘Z takes it back to the look before either sheet");
    }
}

/// The same for Customize: Cancel, Edit… again, a color and Done before the main window has
/// run a frame keep that color; a ⌘Z pressed before the Cancel undoes nothing after it.
#[test]
fn done_in_the_customize_sheet_reopened_before_the_next_frame_keeps_its_color() {
    use crate::model::settings::customize as cz;
    let red = Tint::Color(Rgb::Srgb([0xff, 0, 0]));
    let set = |d: &mut Desk, hex: &'static str| {
        d.settings.update(move |s, _| {
            cz::open_picker(s, crate::model::settings::Side::Only(Appearance::Light), "tile");
            cz::field(s).text = hex.to_owned();
            cz::submit_hex(s);
        });
    };
    let (_dir, path) = gui_json();
    let mut d = customize_sheet(&path);
    let before = d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile");
    set(&mut d, "#3366ff");
    set(&mut d, "#00ff00");
    // The picker closes, so ⌘Z is the sheet's, not the hex field's.
    d.settings.update(|s, _| cz::close_picker(s));
    d.settle();
    // ⌘Z, Cancel, Edit…, a color, Done: Settings alone.
    d.settings.key(super::cmd('z'));
    d.settings.frame(super::super::FRAME);
    d.settings.update(|s, _| cz::cancel(s));
    assert_eq!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), before, "discarded at once");
    d.settings.update(|s, _| cz::open(s));
    set(&mut d, "#ff0000");
    d.settings.update(|s, _| cz::done(s));
    d.settle();
    assert_eq!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), red, "Done keeps the color");
    assert!(kept_tints(&path).is_some_and(|k| !k.is_empty()), "in gui.json too");
    assert_eq!(steps(&d), 1, "one step");
    d.settings.key(super::cmd('z'));
    d.settle();
    assert_eq!(
        d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"),
        before,
        "⌘Z takes it back to the icon before either sheet"
    );
}

/// The same for the Customize sheet: a tab or App icon… from the palette discards its picks.
#[test]
fn going_elsewhere_with_the_customize_sheet_open_discards_its_changes() {
    for place in ["network", "app icon"] {
        let (_dir, path) = gui_json();
        let mut d = customize_sheet(&path);
        let before = d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile");
        pick(&mut d);
        from_the_palette(&mut d, place);
        if place == "app icon" {
            // Its sheet is open now, with a session of its own: close it before counting.
            press(&mut d, "icons-done");
        }
        assert_eq!(kept_tints(&path).filter(|k| !k.is_empty()), None, "{place}: nothing kept");
        assert_eq!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), before, "{place}: the icon as before");
        assert_eq!(steps(&d), 0, "{place}: no step");
    }
}

/// ⌘W closes the front-most thing: a sheet over Settings first (discarding), then, pressed again,
/// Settings.
#[test]
fn a_second_cmd_w_closes_settings_after_the_theme_sheet() {
    let (_dir, path) = gui_json();
    let mut d = theme_sheet(&path);
    edit_color(&mut d);
    d.key(super::cmd('w'));
    d.settle();
    assert!(d.shown().settings, "the sheet went, Settings stays");
    d.key(super::cmd('w'));
    d.settle();
    assert!(!d.shown().settings, "a second ⌘W closes Settings");
}

/// An App icon picked is kept in `gui.json` as the app keeps it, on every platform, and is the
/// choice again when Settings next reads the file.
#[test]
fn an_app_icon_picked_is_kept_and_comes_back() {
    let (_dir, path) = gui_json();
    let mut d = super::appearance_tab();
    let style = Looks::default().app_icons();
    d.settings.state.app_icon = crate::kept_app_icon(&path, Some(manifest()), style.clone(), |_| {});
    press(&mut d, "app-icon-choose");
    press(&mut d, "icon-pair-3");
    press(&mut d, "icons-done");
    let picked = manifest().pairs()[3].icons();
    let kept: Option<Icons> = file::read_at(&path, app_icon::SETTING);
    assert_eq!(kept, Some(picked.clone()), "kept in gui.json");
    let again = crate::kept_app_icon(&path, Some(manifest()), style, |_| {});
    assert_eq!(again.choice, Some(picked), "read back");
}
