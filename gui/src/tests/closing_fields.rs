//! A field being typed in, closed in every way a person can, in every style, with and without Reduce Motion: what it
//! edited is gone while a style still draws it on its way out (#1891).

use rune::{Key, KeyEvent, Mods, Runtime};

use super::wired::{every_style, in_style_with};
use super::*;
use crate::model::settings::{SettingsWindow, Tab};
use crate::model::{placing, renaming};
use crate::style::AppStyle;

/// What a person does to close it.
#[derive(Debug)]
enum By {
    Key(Key),
    CloseWindow,
    Click(&'static str),
    Outside,
    /// The torrent leaves the list, removed by the command line.
    Removed,
}

const RETURN: By = By::Key(Key::Enter);
const ESCAPE: By = By::Key(Key::Escape);

/// No frame between the events, as when they come faster than the window draws.
fn does<S: 'static>(rt: &mut Runtime<S>, by: &By) {
    let click = |rt: &mut Runtime<S>, x, y| {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    };
    match by {
        By::Key(key) => rt.key(KeyEvent { key: key.clone(), mods: Mods::default() }),
        By::CloseWindow => rt.key(KeyEvent { key: Key::Command('w'), mods: Mods { cmd: true, ..Mods::default() } }),
        By::Click(key) => {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
            click(rt, x, y);
        }
        By::Outside => click(rt, 4.0, 4.0),
        By::Removed => rt.update(|s, _| {
            let s: &mut dyn std::any::Any = s;
            s.downcast_mut::<Phantom>().expect("the main window").table.clear_selection();
        }),
    }
}

fn typed_in<S: 'static>(rt: &Runtime<S>, field: &str) -> bool {
    rt.elements().iter().any(|e| e.focused && !e.exiting && !e.inert && e.path.split('/').any(|part| part == field))
}

/// Opens `field` with `open`, closes it in each of `ways`, and lets it leave.
fn closes<S: 'static>(
    styles: impl Iterator<Item = &'static dyn AppStyle>,
    field: &str,
    ways: &[By],
    open: impl Fn(&'static dyn AppStyle) -> Runtime<S>,
) {
    for style in styles {
        for by in ways {
            for still in [false, true] {
                // Said before, as it's Rune that panics.
                let at = format!("{}, {field}, {by:?}, Reduce Motion {still}", style.id());
                println!("{at}");
                let mut rt = open(style);
                rt.set_system_reduced_motion(still);
                rt.frame(FRAME);
                assert!(typed_in(&rt, field), "{at}: it's being typed in");
                does(&mut rt, by);
                wait(&mut rt, 0.1);
                assert!(!typed_in(&rt, field), "{at}: it's closed");
            }
        }
    }
}

/// Settings has controls the kit's sample style doesn't draw.
fn whole_styles() -> impl Iterator<Item = &'static dyn AppStyle> {
    crate::style::styles().iter().chain(crate::style::begun()).copied()
}

/// A torrent whose file is already in /Films, asked about, its name field open.
fn clash(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut rt = in_style_with(style, MemoryService::new().with_torrents(vec![torrent(0, "A")]).holding("/Films"));
    rt.update(|s, _| crate::model::moving::start(s, vec![0], proto::AbsolutePath::new("/Films").expect("a path")));
    settle(&mut rt);
    does(&mut rt, &RETURN);
    settle(&mut rt);
    rt
}

#[test]
fn a_clashs_name_field_closes() {
    closes(
        every_style(),
        "clash-name-field",
        &[RETURN, ESCAPE, By::Click("clash-move"), By::Click("clash-cancel"), By::Click("close")],
        clash,
    );
}

/// Move to Folder… of a file, its New Folder field open.
fn folders(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut rt = super::folders::open(super::folders::pack(0), (960.0, 600.0));
    super::progress::in_style(&mut rt, style);
    settle(&mut rt);
    rt.update(|s, _| placing::new_folder(s));
    settle(&mut rt);
    for c in ["N", "e", "w"] {
        rt.key(KeyEvent { key: Key::Text(c.into()), mods: Mods::default() });
    }
    rt
}

#[test]
fn a_new_folders_field_closes() {
    closes(
        every_style(),
        "folders-new-field",
        &[RETURN, ESCAPE, By::Click("folders-cancel"), By::Click("folders-move"), By::Click("close")],
        folders,
    );
}

fn pane(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut rt = super::files::selected(super::folders::pack(0), 0, 1);
    super::progress::in_style(&mut rt, style);
    settle(&mut rt);
    rt
}

#[test]
fn a_files_name_field_closes_with_its_pane_too() {
    closes(every_style(), "file-rename-field", &[RETURN, ESCAPE, By::Removed], |style| {
        let mut rt = pane(style);
        rt.update(|s, _| placing::open_rename(s));
        settle(&mut rt);
        rt
    });
}

#[test]
fn a_torrents_name_field_closes_with_its_pane_too() {
    closes(every_style(), "rename-field", &[RETURN, ESCAPE, By::Removed], |style| {
        let mut rt = pane(style);
        rt.update(|s, _| renaming::open(s, 1));
        settle(&mut rt);
        rt
    });
}

/// Settings in `style`, `press`ed in turn, and its field `field` being typed in.
fn settings(style: &'static dyn AppStyle, press: &[&str], field: &'static str) -> Runtime<SettingsWindow> {
    let mut d = super::settings::appearance_tab();
    for half in crate::style::theme::Appearance::BOTH {
        d.main.state.looks.borrow_mut().set(half, crate::style::ThemeHalf::defaults(style));
    }
    d.settle();
    for key in press {
        tap(&mut d.settings, key);
        d.settle();
    }
    d.settings.update(move |_, tx| tx.focus(field, true));
    d.settle();
    d.settings
}

#[test]
fn save_as_closes() {
    closes(whole_styles(), "save-as-field", &[ESCAPE, By::CloseWindow, By::Click("save-as-close")], |style| {
        settings(style, &["save-as-open"], "save-as-field")
    });
}

#[test]
fn saving_a_theme_closes_its_field() {
    closes(whole_styles(), "save-as-field", &[RETURN, By::Click("save-as-save")], |style| {
        let mut rt = settings(style, &["save-as-open"], "save-as-field");
        for c in ["N", "e", "w"] {
            rt.key(KeyEvent { key: Key::Text(c.into()), mods: Mods::default() });
        }
        rt
    });
}

#[test]
fn a_settings_field_closes_with_the_window() {
    closes(whole_styles(), "port-field", &[By::CloseWindow], |style| {
        let mut rt = settings(style, &[], "port-field");
        crate::model::settings::show_tab(&mut rt.state, Tab::Network);
        settle(&mut rt);
        rt.update(|_, tx| tx.focus("port-field", true));
        rt.frame(FRAME);
        rt
    });
}

#[test]
fn a_color_icons_field_closes() {
    closes(whole_styles(), "customize-tile-both", &[ESCAPE, By::CloseWindow, By::Outside], |style| {
        settings(style, &["app-icon-edit", "customize-tile-both-swatch"], "customize-tile-both")
    });
}
