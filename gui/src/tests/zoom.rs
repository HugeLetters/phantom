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
    assert_eq!(percent(&rt), 50, "stops at the bottom");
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
    while percent(&rt) > 50 {
        key(&mut rt, cmd('-'));
    }
    assert!(!item(&rt.state, MAIN, "zoom-out").enabled, "no Zoom Out at 50%");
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

/// The sizes of a window dragged smaller, past where 200% and then any zoom in fits, and back again.
fn dragged_down_and_up() -> Vec<(f32, f32)> {
    let down = (0..=30).map(|i| (1390.0 - 25.0 * i as f32, 970.0 - 21.0 * i as f32));
    down.clone().chain(down.rev()).collect()
}

/// Every frame of that drag shows the zoom its own size has room for, whatever the frame before showed.
fn each_size_has_its_zoom<S: 'static>(rt: &mut Runtime<S>, min: (f32, f32), what: &str) {
    let zoom = crate::model::zoom::Zoom::try_from(200).expect("a step");
    let mut wrong = Vec::new();
    for window in dragged_down_and_up() {
        rt.set_viewport(window, 2.0);
        rt.frame(FRAME);
        let (shown, room) = (rt.zoom(), zoom.shown(window, min));
        if (shown - room).abs() > 0.001 {
            wrong.push(format!("{window:?}: {shown}, not {room}"));
        }
    }
    assert!(wrong.is_empty(), "{what}: {} frames at another zoom\n{}", wrong.len(), wrong.join("\n"));
}

const STYLES: [&dyn crate::style::AppStyle; 2] = [&crate::style::phantom::PHANTOM, &crate::style::thieves::THIEVES];

/// The main window dragged smaller and larger shows one zoom per size (#1621). Rune builds the view again at the old zoom
/// in a frame that changes which of the list's rows are in sight.
#[test]
fn a_size_of_the_main_window_has_one_zoom_whichever_way_its_dragged() {
    for style in STYLES {
        let mut rt = app(MemoryService::new().with_torrents((0..60).map(|i| torrent(i, &format!("Torrent {i:02}"))).collect()));
        super::progress::in_style(&mut rt, style);
        while rt.state.zoom.borrow_mut().step(crate::model::zoom::Step::In) {}
        settle(&mut rt);
        each_size_has_its_zoom(&mut rt, MAIN_MIN, style.id());
    }
}

/// And Settings, on a tab and with a sheet open.
#[test]
fn a_size_of_settings_has_one_zoom_whichever_way_its_dragged() {
    for style in STYLES {
        for scene in ["settings", "settings-icons"] {
            let (_, set) = crate::scenes::SETTINGS.iter().find(|(name, _)| *name == scene).expect("the scene");
            let mut rt = super::grounds::settings_window(*set, style);
            while rt.state.zoom.borrow_mut().step(crate::model::zoom::Step::In) {}
            settle(&mut rt);
            each_size_has_its_zoom(&mut rt, SETTINGS_MIN, &format!("{}, {scene}", style.id()));
        }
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
    assert_eq!(text(&d).as_deref(), Some("100%"));
}
