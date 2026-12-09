//! The zoom (#1018): ⌘+, ⌘−, ⌘0 and the View menu's items scale every window, one zoom for both,
//! never past what leaves a window's view at its minimum size.

use super::*;
use crate::commands::Command;
use crate::menu_bar::{Around, Item, Menu, Own, build};
use crate::model::zoom::{MAIN_MIN, SETTINGS_MIN};

const MAIN: Around = Around { front: Some(Which::Main), panel: false };
const SETTINGS: Around = Around { front: Some(Which::Settings), panel: false };

fn cmd(c: char) -> KeyEvent {
    KeyEvent { key: Key::Command(c), mods: Mods { cmd: true, ..Mods::default() } }
}

/// ⌘+ as a US keyboard types it: ⇧⌘=, which arrives as the sign with ⇧ held.
fn cmd_shift(c: char) -> KeyEvent {
    KeyEvent { key: Key::Command(c), mods: Mods { cmd: true, shift: true, ..Mods::default() } }
}

fn percent(rt: &Runtime<Phantom>) -> u16 {
    rt.state.zoom.borrow().get().percent()
}

fn item(s: &Phantom, around: Around, id: &str) -> Own {
    build(s, around).iter().flat_map(Menu::own).find(|o| o.id == id).unwrap_or_else(|| panic!("no {id}")).clone()
}

fn view_items(s: &Phantom) -> Vec<String> {
    let view = build(s, MAIN).into_iter().find(|m| m.name == "View").expect("a View menu");
    view.items
        .iter()
        .filter_map(|i| match i {
            Item::Own(own) => Some(format!("{}  {}{}", own.title, own.keys_hint(), if own.enabled { "" } else { "  (greyed)" })),
            _ => None,
        })
        .collect()
}

impl Own {
    fn keys_hint(&self) -> String {
        match self.keys {
            crate::menu_bar::Keys::None => String::new(),
            crate::menu_bar::Keys::Matched(k) | crate::menu_bar::Keys::Shown(k) => k.hint(),
        }
    }
}

fn key(rt: &mut Runtime<Phantom>, ev: KeyEvent) {
    rt.key(ev);
    settle(rt);
}

#[test]
fn the_keys_step_the_zoom_and_actual_size_returns_to_100() {
    let mut rt = app(MemoryService::new());
    assert_eq!(percent(&rt), 100);
    key(&mut rt, cmd_shift('+'));
    assert_eq!(percent(&rt), 110, "⌘+, as typed with ⇧");
    key(&mut rt, cmd('='));
    assert_eq!(percent(&rt), 125, "⌘=, the same key with no ⇧");
    key(&mut rt, cmd('+'));
    assert_eq!(percent(&rt), 150);
    key(&mut rt, cmd('-'));
    key(&mut rt, cmd('-'));
    assert_eq!(percent(&rt), 110);
    key(&mut rt, cmd('0'));
    assert_eq!(percent(&rt), 100);
    for _ in 0..12 {
        key(&mut rt, cmd('-'));
    }
    assert_eq!(percent(&rt), 75, "stops at Phantom's bottom, 75%");
    for _ in 0..12 {
        key(&mut rt, cmd('='));
    }
    assert_eq!(percent(&rt), 200, "and at the top");
}

#[test]
fn the_view_menu_has_the_three_items_greyed_at_the_ends() {
    let mut rt = app(MemoryService::new());
    assert_eq!(
        view_items(&rt.state),
        [0, 1, 2, 3].map(|i| {
            let (title, key) = [("Actual Size", "⌘0"), ("Zoom In", "⌘+"), ("Zoom Out", "⌘-"), ("Command Palette…", "⌘P")][i];
            format!("{title}  {}{}", crate::shortcuts::shown(key), if i == 0 { "  (greyed)" } else { "" })
        })
    );
    while percent(&rt) < 200 {
        key(&mut rt, cmd('='));
    }
    assert!(!item(&rt.state, MAIN, "zoom-in").enabled, "no Zoom In at 200%");
    assert!(item(&rt.state, MAIN, "zoom-out").enabled && item(&rt.state, MAIN, "actual-size").enabled);
    while percent(&rt) > 75 {
        key(&mut rt, cmd('-'));
    }
    assert!(!item(&rt.state, MAIN, "zoom-out").enabled, "no Zoom Out at 75%, Phantom's bottom");
    assert!(item(&rt.state, MAIN, "zoom-in").enabled);
    // Also with Settings in front, where the keys work too.
    assert!(item(&rt.state, SETTINGS, "zoom-in").enabled);
}

#[test]
fn a_menu_pick_zooms_as_the_key_does() {
    let mut rt = app(MemoryService::new());
    let pick = item(&rt.state, MAIN, "zoom-in").pick;
    rt.update(move |s, tx| crate::menu_bar::run(s, &pick, MAIN, tx));
    settle(&mut rt);
    assert_eq!(percent(&rt), 110);
}

#[test]
fn the_palette_lists_the_zoom_commands_that_can_change_it() {
    let mut rt = app(MemoryService::new());
    let ctx = crate::commands::Context::main(&rt.state, crate::commands::Focus::List);
    let on = |c: InApp| Command::App(c).offer(&ctx).enabled();
    assert!(on(InApp::ZoomIn) && on(InApp::ZoomOut) && !on(InApp::ActualSize));
    key(&mut rt, cmd('='));
    let ctx = crate::commands::Context::main(&rt.state, crate::commands::Focus::List);
    assert!(Command::App(InApp::ActualSize).offer(&ctx).enabled());
}

/// A theme declares its zoom range: Phantom's is 75–200%, a theme that says nothing has every step.
/// The zoom kept doesn't move when the theme changes; the window shows it clamped, and the steps,
/// the menu and ⌘0 follow what's shown.
#[test]
fn a_theme_declares_the_zooms_it_supports() {
    use crate::theme::preset::Appearance;
    use crate::theme::tests::SAMPLE;
    use crate::theme::{Theme, ThemeLook, phantom::PHANTOM};
    assert_eq!(PHANTOM.zoom_range(), 75..=200);
    assert_eq!(SAMPLE.zoom_range(), crate::model::zoom::FULL, "the default is every step");

    let mut rt = app(MemoryService::new());
    let mut retheme = |rt: &mut Runtime<Phantom>, theme: &'static dyn Theme| {
        rt.update(move |s, _| s.looks.borrow_mut().set(Appearance::Dark, ThemeLook::defaults(theme)));
        settle(rt);
        settle(rt);
    };
    retheme(&mut rt, &SAMPLE);
    for _ in 0..12 {
        key(&mut rt, cmd('-'));
    }
    assert_eq!(percent(&rt), 50, "a theme with every step goes to 50%");
    assert_eq!(rt.zoom(), 0.5);

    // Phantom shows 75% and keeps 50%: the floor, Zoom Out greyed, ⌘− does nothing.
    retheme(&mut rt, &PHANTOM);
    assert_eq!(percent(&rt), 75, "shown clamped");
    assert_eq!(rt.state.zoom.borrow().kept().percent(), 50, "the zoom kept stays");
    assert_eq!(rt.zoom(), 0.75);
    assert!(!item(&rt.state, MAIN, "zoom-out").enabled, "no Zoom Out at the theme's bottom");
    assert!(item(&rt.state, MAIN, "zoom-in").enabled && item(&rt.state, MAIN, "actual-size").enabled);
    key(&mut rt, cmd('-'));
    assert_eq!(rt.state.zoom.borrow().kept().percent(), 50, "⌘− at the floor changes nothing");
    // Zoom In steps from what's shown: 75 → 90.
    key(&mut rt, cmd('='));
    assert_eq!(percent(&rt), 90);

    // Back to a theme with every step, nothing was lost.
    key(&mut rt, cmd('0'));
    assert_eq!(percent(&rt), 100, "⌘0 is 100% in every theme");
    retheme(&mut rt, &SAMPLE);
    for _ in 0..12 {
        key(&mut rt, cmd('-'));
    }
    assert_eq!(rt.state.zoom.borrow().kept().percent(), 50);
    retheme(&mut rt, &PHANTOM);
    assert_eq!(rt.zoom(), 0.75, "Phantom shows it clamped");
    retheme(&mut rt, &SAMPLE);
    assert_eq!(rt.zoom(), 0.5, "and the theme with every step shows the zoom kept");
}

/// The view is laid out in the window's points over the zoom: at 150% a 960x540 window is a 640x360 view.
#[test]
fn the_view_is_the_window_over_the_zoom() {
    let mut rt = app(MemoryService::new());
    while percent(&rt) < 150 {
        key(&mut rt, cmd('='));
    }
    assert_eq!(rt.zoom(), 1.5);
    assert_eq!(rt.viewport(), (640.0, 360.0));
}

/// A window never shows a zoom that leaves its view under the smallest window the layout supports:
/// at its minimum size, none; where it has the room, in full; and the zoom kept stays 200%.
#[test]
fn a_window_never_zooms_past_its_minimum_size() {
    let mut rt = app(MemoryService::new());
    while percent(&rt) < 200 {
        key(&mut rt, cmd('='));
    }
    for (window, want) in [(MAIN_MIN, 1.0), ((960.0, 540.0), 1.5), ((1280.0, 640.0), 2.0), ((1600.0, 1000.0), 2.0)] {
        rt.set_viewport(window, 2.0);
        settle(&mut rt);
        settle(&mut rt);
        assert_eq!(rt.zoom(), want, "{window:?}");
        let (w, h) = rt.viewport();
        assert!(w >= MAIN_MIN.0 && h >= MAIN_MIN.1, "{window:?}: the view is {w}x{h}, under the minimum");
        assert_eq!(percent(&rt), 200, "the zoom kept doesn't move with the window");
    }
}

/// Both windows show the one zoom; a key in either changes both.
#[test]
fn both_windows_share_the_zoom() {
    let mut d = desk(MemoryService::new());
    d.settings.update(|s, _| crate::model::settings::open(s));
    d.settle();
    d.front(Which::Settings);
    d.key(cmd('='));
    d.settle();
    assert_eq!(d.main.state.zoom.borrow().get().percent(), 110, "a key in Settings zooms the main window");
    d.front(Which::Main);
    d.key(cmd('='));
    d.settle();
    d.settings.settle_all();
    assert_eq!(d.settings.state.zoom.borrow().get().percent(), 125);
    assert_eq!(d.settings.zoom(), 1.25, "Settings shows it at its own size, which has the room");
    d.settings.set_viewport(SETTINGS_MIN, 2.0);
    d.settle();
    assert_eq!(d.settings.zoom(), 1.0, "and none at its minimum");
}

/// Settings' Appearance tab shows the zoom, with the buttons that step it.
#[test]
fn settings_appearance_shows_and_steps_the_zoom() {
    let mut d = desk(MemoryService::new());
    d.settings.update(|s, _| crate::model::settings::open(s));
    d.settings.update(|s, _| crate::model::settings::show_tab(s, crate::model::settings::Tab::Appearance));
    d.settle();
    let text = |d: &Desk| d.settings.elements().into_iter().find(|e| e.key.as_deref() == Some("zoom-value")).and_then(|e| e.text);
    assert_eq!(text(&d).as_deref(), Some("100%"));
    tap(&mut d.settings, "zoom-in");
    d.settle();
    assert_eq!(text(&d).as_deref(), Some("110%"));
    assert_eq!(d.main.state.zoom.borrow().get().percent(), 110, "the main window's too");
    tap(&mut d.settings, "zoom-actual");
    d.settle();
    for _ in 0..6 {
        tap(&mut d.settings, "zoom-out");
        d.settle();
    }
    assert_eq!(text(&d).as_deref(), Some("75%"), "Phantom's bottom");
    tap(&mut d.settings, "zoom-out");
    d.settle();
    assert_eq!(text(&d).as_deref(), Some("75%"), "the − of Settings' row is off at the bottom");
    tap(&mut d.settings, "zoom-in");
    d.settle();
    tap(&mut d.settings, "zoom-actual");
    d.settle();
    assert_eq!(text(&d).as_deref(), Some("100%"));
}
