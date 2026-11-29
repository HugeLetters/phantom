//! When a sheet's edits are kept (#470): they're shown as they're made and written to `gui.json`
//! once, by Done. Cancel, Escape, the window closing and the app quitting with the sheet open
//! keep none of them, and nothing else written to `gui.json` meanwhile carries them along.

use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent, Mods};

use super::super::Desk;
use super::customize;
use super::{accent_sheet_keeping, manifest, press, type_into};
use crate::model::settings::{AppIcon, IconChange};
use crate::platform::app_icon::{self, Icons};
use crate::settings::file;
use crate::theme::icon::{self, IconSettings, Tint};
use crate::theme::preset::{self, Appearance, LookPreset, Looks};
use crate::theme::setting::Rgb;
use crate::windows::Which;

/// Something else's key in `gui.json`, written as the app writes its own.
const OTHER: &str = "recent_folders";

fn gui_json() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gui.json");
    (dir, path)
}

/// The Look Preset's Accent in each half, as `gui.json` holds it.
fn kept_accents(path: &Path) -> Vec<String> {
    let stored: preset::Stored = file::read_at(path, preset::SETTING).expect("kept");
    let json = serde_json::to_value(stored).unwrap();
    ["light", "dark"].map(|half| json[half]["settings"]["accent"].to_string()).to_vec()
}

/// The Active look's sheet open, its Accent kept in `path` as it changes; black in `gui.json`.
fn look_sheet(path: &Path) -> Desk {
    let at = path.to_owned();
    let d = accent_sheet_keeping(move |preset: &LookPreset| file::keep_at(&at, preset::SETTING, Some(&preset.stored())).unwrap());
    // What the app started with is in the file, as startup leaves it.
    let looks = d.main.state.looks.borrow();
    file::keep_at(path, preset::SETTING, Some(&looks.preset().stored())).unwrap();
    drop(looks);
    d
}

/// A color typed into the sheet and applied.
fn edit_color(d: &mut Desk) {
    type_into(d, "edit-accent-both", "#3366ff");
    d.settings.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    d.settle();
}

fn shown_accent(d: &Desk) -> String {
    d.main.state.looks.borrow().preset().light.settings.get("accent").map(|v| format!("{v:?}")).unwrap()
}

#[test]
fn the_look_sheet_shows_a_color_at_once_and_keeps_it_on_done() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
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
fn the_look_sheets_cancel_and_escape_keep_nothing() {
    for escape in [false, true] {
        let (_dir, path) = gui_json();
        let mut d = look_sheet(&path);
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
fn quitting_with_the_look_sheet_open_keeps_nothing() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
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

/// ⌘W with the sheet open, a change made: the sheet closes as the window's close button closes it,
/// putting the look back, writing nothing and leaving no step for ⌘Z.
#[test]
fn cmd_w_with_the_look_sheet_open_discards_its_changes() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
    let before = std::fs::read(&path).unwrap();
    let old = shown_accent(&d);
    edit_color(&mut d);
    assert_ne!(shown_accent(&d), old, "shown while open");
    d.key(super::cmd('w'));
    d.settle();
    assert!(d.settings.state.sheet.as_ref().is_none_or(|sheet| sheet.target().is_none()), "the sheet is closed");
    assert_eq!(shown_accent(&d), old, "the look is as before");
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing written");
    assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "no step for ⌘Z");
}

/// How a sheet with a change made ends: Done keeps it as one undo step; Cancel, Escape, ⌘W and the
/// close button put the look back and leave no step.
#[test]
fn the_look_sheet_leaves_one_undo_step_on_done_and_none_otherwise() {
    for end in ["done", "cancel", "escape", "cmd-w", "close-button"] {
        let (_dir, path) = gui_json();
        let mut d = look_sheet(&path);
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
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo Edit of the Active look", "{end}: one step");
        } else {
            assert_eq!(shown_accent(&d), old, "{end}: put back");
            assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "{end}: no step");
        }
    }
}

#[test]
fn closing_the_settings_window_with_the_look_sheet_open_keeps_nothing() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
    let before = std::fs::read(&path).unwrap();
    let old = shown_accent(&d);
    edit_color(&mut d);
    d.close_button(Which::Settings);
    d.settle();
    assert_eq!(std::fs::read(&path).unwrap(), before, "nothing written");
    assert_eq!(shown_accent(&d), old, "and what it showed is back");
}

#[test]
fn another_write_to_gui_json_while_the_look_sheet_is_open_carries_none_of_its_edits() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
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
    press(&mut d, "app-icon-customize");
    d
}

/// A tile color set in Light.
fn pick(d: &mut Desk) {
    press(d, "customize-tile-light-swatch");
    d.settings.update(|_, _| {});
    let (x, y) = d.settings.find("customize-tile-light-square").expect("its square");
    d.settings.pointer_down(x, y);
    d.settings.pointer_up(x, y);
    d.settle();
    assert!(matches!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), Tint::Color(Rgb(_))), "shown");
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

/// What the main window's palette is asked for: ⌘P, `text`, Return, as a person goes elsewhere in
/// Settings from the main window with a sheet open.
fn from_the_palette(d: &mut Desk, text: &str) {
    d.front(Which::Main);
    d.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event());
    d.settle();
    for c in text.chars() {
        d.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    d.settle();
    d.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    d.settle();
}

/// Going elsewhere with the Look sheet open (a tab, App icon…, another preset's Edit…) ends it as
/// Cancel does: the look is back, `gui.json` is as it was, and there's no step for ⌘Z. Only Done
/// keeps.
#[test]
fn going_elsewhere_with_the_look_sheet_open_discards_its_changes() {
    for place in ["a tab", "App icon…", "another preset"] {
        let (_dir, path) = gui_json();
        let mut d = look_sheet(&path);
        let before = std::fs::read(&path).unwrap();
        let old = shown_accent(&d);
        edit_color(&mut d);
        assert_ne!(shown_accent(&d), old, "{place}: shown while open");
        match place {
            "a tab" => from_the_palette(&mut d, "network"),
            "App icon…" => from_the_palette(&mut d, "app icon"),
            _ => {
                let list = ["System", "Night"]
                    .map(|n| crate::theme::saved::SavedPreset {
                        name: crate::theme::saved::Name::parse(n).unwrap(),
                        preset: LookPreset::fresh(),
                    })
                    .to_vec();
                d.settings.state.saved.set(list);
                d.settings.update(|s, _| crate::model::settings::presets::edit(s, 1));
                d.settle();
            }
        }
        assert_eq!(shown_accent(&d), old, "{place}: the look is back");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{place}: nothing written");
        assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "{place}: no step");
    }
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
        assert_eq!(kept_tints(&path).filter(|k| !k.is_empty()), None, "{place}: nothing kept");
        assert_eq!(d.settings.state.app_icon.tint("phantom", Appearance::Light, "tile"), before, "{place}: the icon as before");
        assert_eq!(crate::changes::menu_title(&d.main.state), "Undo", "{place}: no step");
    }
}

/// ⌘W closes the front-most thing: a sheet over Settings first (discarding), then, pressed again,
/// Settings.
#[test]
fn a_second_cmd_w_closes_settings_after_the_look_sheet() {
    let (_dir, path) = gui_json();
    let mut d = look_sheet(&path);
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
    let theme = Looks::default().app_icons();
    d.settings.state.app_icon = crate::kept_app_icon(&path, Some(manifest()), theme.clone(), |_| {});
    press(&mut d, "app-icon-edit");
    press(&mut d, "icon-pair-3");
    press(&mut d, "icons-done");
    let picked = manifest().pairs()[3].icons();
    let kept: Option<Icons> = file::read_at(&path, app_icon::SETTING);
    assert_eq!(kept, Some(picked.clone()), "kept in gui.json");
    let again = crate::kept_app_icon(&path, Some(manifest()), theme, |_| {});
    assert_eq!(again.choice, Some(picked), "read back");
}
