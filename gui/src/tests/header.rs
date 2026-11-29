//! The header off the Mac (`platform::header`, `views::header_menu`): the window buttons where
//! GNOME's layout puts them, the toolbar between, the main menu (☰) at the other end, and in it
//! the menu bar's menus, as the menu bar has them for the same state.

use rune::{Key, KeyEvent, Modifier, Mods};

use super::*;
use crate::menu::{Menu, Open};
use crate::menu_bar::{Around, Item, Keys};
use crate::platform::header::{Gnome, Mac, Side, Still};
use crate::views::toolbar::{DRAG_MIN, PLACEHOLDERS};

const AROUND: Around = Around { front: Some(Which::Main), panel: false };

/// GNOME's `button-layout`s: its default (close alone, at the right), all three at the right, and
/// all three at the left.
const LAYOUTS: [&str; 3] = ["appmenu:close", ":minimize,maximize,close", "close,minimize,maximize:"];

/// The app with Linux's header, its window buttons as `layout` puts them: what Rune's frame reports
/// of them (`Cx::chrome_insets`), which the GNOME adapter reads.
fn on_linux(service: MemoryService, layout: &str, dark: bool) -> Runtime<Phantom> {
    let mut rt = app_in(service, dark);
    rt.state.frame = Box::new(Gnome);
    rt.set_modifier_keys(true);
    let buttons = Still::gnome(layout).buttons;
    let mut insets = rune::ChromeInsets::default();
    match buttons.side {
        Side::Left => insets.leading = buttons.width,
        Side::Right => insets.trailing = buttons.width,
    }
    insets.height = crate::theme::Spacing::phantom().toolbar;
    rt.set_chrome_insets(insets);
    settle(&mut rt);
    rt
}

fn resize(rt: &mut Runtime<Phantom>, w: f32, h: f32) {
    rt.set_viewport((w, h), 2.0);
    for _ in 0..3 {
        settle(rt);
    }
}

fn element(rt: &Runtime<Phantom>, key: &str) -> Option<rune::ElementInfo> {
    let suffix = format!("/{key}");
    rt.elements().into_iter().find(|e| !e.exiting && (e.key.as_deref() == Some(key) || e.path.ends_with(&suffix)))
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    element(rt, key).unwrap_or_else(|| panic!("no {key:?}")).rect
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] - 0.5 && b[0] < a[0] + a[2] - 0.5 && a[1] < b[1] + b[3] - 0.5 && b[1] < a[1] + a[3] - 0.5
}

fn press(rt: &mut Runtime<Phantom>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt);
}

fn alt(rt: &mut Runtime<Phantom>, pressed: bool) {
    let mods = Mods { alt: pressed, ..Mods::default() };
    rt.key(KeyEvent { key: Key::Modifier { modifier: Modifier::AltLeft, pressed }, mods });
    settle(rt);
}

fn header_open(rt: &Runtime<Phantom>) -> bool {
    rt.state.menu == Menu::Open(Open::Header) && drawn_menu(rt, "header-menu").is_some()
}

/// A row of a drawn menu: its label, whether it can be picked, and the texts it shows (its key).
#[derive(Debug, PartialEq)]
struct Row {
    label: String,
    enabled: bool,
    hint: Option<String>,
}

/// The rows the open menu `menu` draws, separators left out.
fn rows(rt: &Runtime<Phantom>, menu: &str) -> Vec<Row> {
    let elements = rt.elements();
    let Some(surface) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(&format!("{menu}-menu"))) else {
        panic!("no menu {menu:?} drawn")
    };
    let within = |e: &&rune::ElementInfo| !e.exiting && e.path.starts_with(&format!("{}/", surface.path));
    // Each label shown whole: its text's box as wide as the label set whole.
    let ui = crate::ui::Ui::phantom(true);
    for text in elements.iter().filter(within).filter(|e| e.role == "menuitem") {
        let label = text.label.clone().unwrap_or_default();
        let shown = elements.iter().find(|e| !e.exiting && e.path.starts_with(&text.path) && e.text.as_deref() == Some(label.as_str()));
        let width = shown.map_or(0.0, |e| e.rect[2]);
        assert!(width + 0.5 >= ui.label_width(&label), "{menu}: {label:?} cut to {width} of {}", ui.label_width(&label));
    }
    let inside = |e: &&rune::ElementInfo| within(e) && e.role == "menuitem";
    elements
        .iter()
        .filter(inside)
        .map(|e| {
            let label = e.label.clone().unwrap_or_default();
            let texts = generated::texts_under(rt, e.key.as_deref().unwrap_or_default());
            let hint = texts.into_iter().find(|t| *t != label);
            Row { label, enabled: e.focusable, hint }
        })
        .collect()
}

/// What the menu bar's `items` show, as rows: the Mac's own left out are about Phantom and hiding
/// it, which the main menu has no use for off the Mac.
fn bar_rows(items: &[Item]) -> Vec<Row> {
    const MAC_ONLY: [&str; 2] = ["About Phantom", "Hide Phantom"];
    let hint = |keys: Keys| match keys {
        Keys::None => None,
        Keys::Matched(k) | Keys::Shown(k) => Some(k.hint()),
    };
    items
        .iter()
        .filter_map(|item| match item {
            Item::Separator => None,
            Item::Own(own) => Some(Row { label: own.title.clone(), enabled: own.enabled, hint: hint(own.keys) }),
            Item::Submenu { title, enabled, .. } => Some(Row { label: (*title).into(), enabled: *enabled, hint: None }),
            Item::Standard { shown: false, .. } => None,
            Item::Standard { title, keys, enabled, .. } => Some(Row { label: title.clone(), enabled: *enabled, hint: Some(keys.hint()) }),
            Item::System { title, .. } if MAC_ONLY.contains(title) => None,
            Item::System { title, keys, .. } => Some(Row { label: (*title).into(), enabled: true, hint: keys.map(|k| k.hint()) }),
        })
        .collect()
}

/// Clicks the open menu `menu`'s row labelled `label`; the key of the row.
fn click_row(rt: &mut Runtime<Phantom>, menu: &str, label: &str) -> String {
    let surface = element(rt, &format!("{menu}-menu")).expect("the menu drawn");
    let row = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "menuitem" && e.path.starts_with(&surface.path) && e.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no row {label:?} in {menu}: {:?}", drawn_menu(rt, menu)));
    let (x, y) = (row.rect[0] + row.rect[2] / 2.0, row.rect[1] + row.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    row.key.expect("a row has a key")
}

/// Each of the main menu's submenus, opened in turn: its name and its rows.
fn main_menu(rt: &mut Runtime<Phantom>) -> (Vec<Row>, Vec<(String, Vec<Row>)>) {
    let top = rows(rt, "header-menu");
    let subs = top
        .iter()
        .filter(|row| ["File", "Edit", "Torrent", "View", "Window", "Help"].contains(&row.label.as_str()))
        .map(|row| {
            let key = click_row(rt, "header-menu", &row.label);
            (row.label.clone(), rows(rt, &format!("{key}-sub")))
        })
        .collect();
    (top, subs)
}

/// The states a person leaves the window in before opening the menu: an empty list, a list with
/// nothing selected, one torrent running, one paused, two selected, and a Remove just made (Undo).
fn states() -> Vec<(&'static str, Runtime<Phantom>)> {
    let list = || {
        let paused = TorrentInfo { status: Status::Paused, ..torrent(1, "Paused") };
        MemoryService::new().with_torrents(vec![torrent(0, "Running"), paused, torrent(2, "Third")])
    };
    let mut out = vec![("empty", on_linux(MemoryService::new(), LAYOUTS[0], true)), ("none selected", on_linux(list(), LAYOUTS[0], true))];
    let mut one = on_linux(list(), LAYOUTS[0], true);
    tap(&mut one, "rows/0");
    out.push(("one running", one));
    let mut paused = on_linux(list(), LAYOUTS[0], true);
    tap(&mut paused, "rows/1");
    out.push(("one paused", paused));
    let mut two = on_linux(list(), LAYOUTS[0], true);
    tap(&mut two, "rows/0");
    press(&mut two, Key::Down, Mods { shift: true, ..Mods::default() });
    out.push(("two", two));
    let mut removed = on_linux(list(), LAYOUTS[0], true);
    tap(&mut removed, "rows/2");
    shortcut(&mut removed, crate::commands::OnTorrents::Remove);
    out.push(("removed", removed));
    out
}

/// The main menu is the menu bar, one declaration: for every state, each of its menus lists the
/// menu bar's items for that state, with their names, keys and greying, About and Hide left out;
/// the app menu's items follow the menus.
#[test]
fn the_main_menu_shows_the_menu_bars_items_greyed_as_it_greys_them() {
    for (state, mut rt) in states() {
        let bar = crate::menu_bar::build(&rt.state, AROUND);
        tap(&mut rt, crate::views::header_menu::BUTTON);
        assert!(header_open(&rt), "{state}: the main menu opens on a click");
        let (top, subs) = main_menu(&mut rt);
        let names: Vec<&str> = top.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(names, ["File", "Edit", "Torrent", "View", "Window", "Settings…", "Quit Phantom"], "{state}");
        for (name, rows) in subs {
            let menu = bar.iter().find(|m| m.name == name).expect("a menu of the menu bar's");
            assert_eq!(rows, bar_rows(&menu.items), "{state}: {name}");
        }
        let app = bar.iter().find(|m| m.name == "Phantom").unwrap();
        assert_eq!(top[5..], bar_rows(&app.items)[..], "{state}: the app menu's own");
        // Something in each state is greyed, and something isn't: the states reach both.
        assert!(bar.iter().flat_map(|m| bar_rows(&m.items)).any(|r| !r.enabled), "{state}: something greyed");
    }
}

/// Its picks do what the menu bar's do: Torrent ▸ Pause pauses the selection, a greyed item does
/// nothing, and Edit ▸ Undo, whose key the menu hands the window, takes the Remove back.
#[test]
fn a_pick_in_the_main_menu_runs_its_item() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "Running"), torrent(1, "Other")]), LAYOUTS[0], true);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::header_menu::BUTTON);
    let torrent_menu = click_row(&mut rt, "header-menu", "Torrent");
    click_row(&mut rt, &format!("{torrent_menu}-sub"), "Pause");
    assert!(!header_open(&rt), "a pick closes it");
    assert_eq!(find_torrent(&rt, 0).status, Status::Paused);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "the selection's only");

    tap(&mut rt, crate::views::header_menu::BUTTON);
    let torrent_menu = click_row(&mut rt, "header-menu", "Torrent");
    click_row(&mut rt, &format!("{torrent_menu}-sub"), "Cancel Check");
    assert!(header_open(&rt), "a greyed item is no pick");

    press(&mut rt, Key::Escape, Mods::default());
    assert!(!header_open(&rt), "Escape closes it");
    shortcut(&mut rt, crate::commands::OnTorrents::Remove);
    assert!(rt.state.torrents.iter().all(|t| t.id != 0), "removed");
    tap(&mut rt, crate::views::header_menu::BUTTON);
    let edit = click_row(&mut rt, "header-menu", "Edit");
    let undo = rows(&rt, &format!("{edit}-sub")).into_iter().next().expect("Undo first").label;
    click_row(&mut rt, &format!("{edit}-sub"), &undo);
    for _ in 0..10 {
        settle(&mut rt);
    }
    assert!(rt.state.torrents.iter().any(|t| t.id == 0), "back in the list by Edit ▸ {undo}");
}

/// F10 opens the main menu and closes it; so does Alt pressed and let go alone. Alt held for
/// another key opens nothing. On the Mac, with its menu bar, neither does anything.
#[test]
fn alt_and_f10_open_the_main_menu() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "a")]), LAYOUTS[0], true);
    let f10 = |rt: &mut Runtime<Phantom>| press(rt, Key::Function(10), Mods::default());
    f10(&mut rt);
    assert!(header_open(&rt), "F10 opens it");
    let focused = rt.elements().into_iter().find(|e| e.focused).map(|e| e.path);
    assert!(focused.is_some_and(|p| p.contains("header-menu")), "with the keyboard in it");
    f10(&mut rt);
    assert!(!header_open(&rt), "F10 again closes it");

    alt(&mut rt, true);
    assert!(!header_open(&rt), "not while Alt is down");
    alt(&mut rt, false);
    assert!(header_open(&rt), "a tap of Alt opens it");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!header_open(&rt));

    alt(&mut rt, true);
    press(&mut rt, Key::Text("f".into()), Mods { alt: true, ..Mods::default() });
    alt(&mut rt, false);
    assert!(!header_open(&rt), "Alt held for another key opens nothing");
    let ctrl = Mods { ctrl: true, cmd: true, ..Mods::default() };
    rt.key(KeyEvent { key: Key::Modifier { modifier: Modifier::AltLeft, pressed: true }, mods: Mods { alt: true, ..ctrl } });
    alt(&mut rt, false);
    assert!(!header_open(&rt), "nor Alt pressed with Ctrl held");

    let mut mac = app(MemoryService::new());
    mac.state.frame = Box::new(Mac);
    mac.set_modifier_keys(true);
    settle(&mut mac);
    assert!(element(&mac, crate::views::header_menu::BUTTON).is_none(), "no ☰ on the Mac");
    f10(&mut mac);
    alt(&mut mac, true);
    alt(&mut mac, false);
    assert_eq!(mac.state.menu, Menu::Closed, "the Mac's menus are the menu bar's");
}

/// The band at every GNOME layout, both Tones, at the default size and the 640 pt minimum: the
/// window buttons' room holds nothing of Phantom's, the main menu sits at the other end, the
/// toolbar between, nothing overlapping or cut, the field's placeholder whole, and room to drag the
/// window either side of the field.
#[test]
fn the_header_fits_whole_wherever_the_window_buttons_are() {
    for layout in LAYOUTS {
        let buttons = Still::gnome(layout).buttons;
        for dark in [true, false] {
            let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "a")]), layout, dark);
            for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
                resize(&mut rt, w, h);
                let at = format!("{layout} at {w} ({})", if dark { "dark" } else { "light" });
                let band = rect(&rt, "toolbar");
                let room = match buttons.side {
                    Side::Left => [0.0, 0.0, buttons.width, band[3]],
                    Side::Right => [w - buttons.width, 0.0, buttons.width, band[3]],
                };
                let controls = [crate::views::header_menu::BUTTON, "magnet-field", "add-focus", "add-file"];
                let rects: Vec<[f32; 4]> = controls.iter().map(|k| rect(&rt, k)).collect();
                for (key, r) in controls.iter().zip(&rects) {
                    assert!(!overlap(*r, room), "{at}: {key} {r:?} in the buttons' room {room:?}");
                    assert!(
                        r[0] >= 0.0 && r[0] + r[2] <= w + 0.5 && r[1] >= 0.0 && r[1] + r[3] <= band[3] + 0.5,
                        "{at}: {key} {r:?} in the band"
                    );
                    for (other, o) in controls.iter().zip(&rects) {
                        assert!(key == other || !overlap(*r, *o), "{at}: {key} {r:?} over {other} {o:?}");
                    }
                }
                for free in ["band-left", "band-right"] {
                    let r = rect(&rt, free);
                    assert!(!overlap(r, room), "{at}: {free} in the buttons' room");
                    assert!(r[2] >= DRAG_MIN - 0.5, "{at}: room to drag at {free}: {r:?}");
                }
                let (menu, field, add_file) = (rects[0], rects[1], rects[3]);
                match buttons.side {
                    Side::Right => assert!(menu[0] + menu[2] <= field[0], "{at}: ☰ at the left, away from the buttons"),
                    Side::Left => assert!(menu[0] >= add_file[0] + add_file[2], "{at}: ☰ at the right, away from the buttons"),
                }
                let placeholder = generated::texts_under(&rt, "magnet-field").concat();
                assert!(PLACEHOLDERS.contains(&placeholder.as_str()), "{at}: {placeholder:?}");
                let cut = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("magnet-field") && e.text.is_some());
                for text in cut {
                    let size = text.text_size.unwrap_or_default();
                    assert!(size[0] <= text.rect[2] + 0.5, "{at}: {:?} cut: {size:?} in {:?}", text.text, text.rect);
                }
                if w >= 960.0 {
                    let add = rect(&rt, "add-focus");
                    let middle = (field[0] + add[0] + add[2]) / 2.0;
                    assert!((middle - w / 2.0).abs() < 1.0, "{at}: the field in the window's middle: {field:?} {add:?}");
                }
            }
        }
    }
}

/// The GNOME adapter reads what Rune's frame takes of the band: buttons at the left as the
/// leading inset, at the right as the trailing one; with none (full screen, a compositor's own
/// frame) the band runs edge to edge, the ☰ at the left as under GNOME's default.
#[test]
fn the_gnome_frame_reads_the_buttons_side_from_rune() {
    for layout in LAYOUTS {
        let rt = on_linux(MemoryService::new(), layout, true);
        let band = rect(&rt, "toolbar");
        let menu = rect(&rt, crate::views::header_menu::BUTTON);
        let buttons = Still::gnome(layout).buttons;
        let toward = |side| match side {
            Side::Left => menu[0] < band[2] / 2.0,
            Side::Right => menu[0] > band[2] / 2.0,
        };
        assert!(toward(buttons.side.other()), "{layout}: ☰ {menu:?} on the side away from the buttons");
    }
    let mut full = on_linux(MemoryService::new(), LAYOUTS[2], true);
    full.set_chrome_insets(rune::ChromeInsets::default());
    settle(&mut full);
    let menu = rect(&full, crate::views::header_menu::BUTTON);
    assert!(menu[0] < 40.0, "no buttons: ☰ at the band's left edge: {menu:?}");
}

/// The Mac's band is as it was before the header seam: its controls where master drew them, with
/// the traffic lights in (67 pt) and in full screen, at the default size and the minimum. The
/// figures are master's, which the Mac's stills match pixel for pixel.
#[test]
fn the_macs_band_is_as_it_was() {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "a")]));
    rt.state.frame = Box::new(Mac);
    let keys = ["band-left", "magnet-field", "add-focus", "add-file", "band-right"];
    let mut seen = Vec::new();
    for (inset, w) in [(67.0, 960.0), (0.0, 960.0), (67.0, 640.0)] {
        rt.set_titlebar_inset(inset);
        resize(&mut rt, w, 400.0);
        let at: Vec<[f32; 4]> = keys.iter().map(|k| rect(&rt, k).map(|v| (v * 4.0).round() / 4.0)).collect();
        seen.push(at);
    }
    let master = [
        [
            [79.0, 0.0, 137.5, 40.0],
            [222.5, 6.0, 460.0, 28.0],
            [688.5, 8.0, 49.25, 24.0],
            [743.5, 8.0, 83.75, 24.0],
            [833.25, 0.0, 114.75, 40.0],
        ],
        [
            [12.0, 0.0, 204.5, 40.0],
            [222.5, 6.0, 460.0, 28.0],
            [688.5, 8.0, 49.25, 24.0],
            [743.5, 8.0, 83.75, 24.0],
            [833.25, 0.0, 114.75, 40.0],
        ],
        [
            [79.0, 0.0, 34.75, 40.0],
            [119.75, 6.0, 345.5, 28.0],
            [471.25, 8.0, 49.25, 24.0],
            [526.25, 8.0, 83.75, 24.0],
            [616.0, 0.0, 12.0, 40.0],
        ],
    ];
    assert_eq!(seen, master.map(|r| r.to_vec()).to_vec());
    assert!(element(&rt, crate::views::header_menu::BUTTON).is_none(), "no main menu on the Mac");
}
