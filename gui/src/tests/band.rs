//! The band off the Mac (`platform::band`, `views::main_menu`): the window buttons where
//! GNOME's layout puts them, the toolbar between, the main menu (☰) at the other end, and in it
//! the menu bar's menus, as the menu bar has them for the same state.

use rune::{Key, KeyEvent, Modifier, Mods};

use super::*;
use crate::menu::{Menu, Open};
use crate::menu_bar::{Around, Item, Keys};
use crate::platform::band::{Linux, Mac, Side, Still, Windows};
use crate::style::theme::Appearance;
use crate::style::{ThemeHalf, begun, styles};
use crate::ui::Entry;
use crate::views::toolbar::{DRAG_MIN, PLACEHOLDERS};

const AROUND: Around = Around { front: Some(Which::Main), panel: false };

/// GNOME's `button-layout`s: its default (close alone, at the right), all three at the right, and
/// all three at the left.
const LAYOUTS: [&str; 3] = ["appmenu:close", ":minimize,maximize,close", "close,minimize,maximize:"];

/// The app with Linux's band, its window buttons as `layout` puts them: what Rune's frame reports
/// of them (`Cx::chrome_insets`), which the `Linux` adapter reads.
fn on_linux(service: MemoryService, layout: &str, dark: bool) -> Runtime<Phantom> {
    let mut rt = app_in(service, dark);
    rt.state.frame = Box::new(Linux::new());
    rt.set_modifier_keys(true);
    let buttons = Still::gnome(layout).buttons;
    let mut insets = rune::ChromeInsets::default();
    match buttons.side {
        Side::Left => insets.leading = buttons.width,
        Side::Right => insets.trailing = buttons.width,
    }
    insets.height = crate::style::phantom::spacing().toolbar;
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

fn main_open(rt: &Runtime<Phantom>) -> bool {
    rt.state.menu == Menu::Open(Open::Main) && drawn_menu(rt, "main-menu").is_some()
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
    let ui = crate::style::Look::phantom(true).ui;
    for text in elements.iter().filter(within).filter(|e| e.role.starts_with("menuitem")) {
        let label = text.label.clone().unwrap_or_default();
        let shown = elements.iter().find(|e| !e.exiting && e.path.starts_with(&text.path) && e.text.as_deref() == Some(label.as_str()));
        let width = shown.map_or(0.0, |e| e.rect[2]);
        assert!(width + 0.5 >= ui.label_width(&label), "{menu}: {label:?} cut to {width} of {}", ui.label_width(&label));
    }
    let inside = |e: &&rune::ElementInfo| within(e) && e.role.starts_with("menuitem");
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
        .find(|e| !e.exiting && e.role.starts_with("menuitem") && e.path.starts_with(&surface.path) && e.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("no row {label:?} in {menu}: {:?}", drawn_menu(rt, menu)));
    let (x, y) = (row.rect[0] + row.rect[2] / 2.0, row.rect[1] + row.rect[3] / 2.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
    row.key.expect("a row has a key")
}

/// What the main menu draws: its top level, each submenu opened in turn (its name and its rows),
/// and in each the submenus it holds (View ▸ Columns, Sort By), opened in turn too: the menu's
/// name, the submenu's, and its rows.
type Drawn = (Vec<Row>, Vec<(String, Vec<Row>)>, Vec<(String, String, Vec<Row>)>);

fn main_menu(rt: &mut Runtime<Phantom>, bar: &[crate::menu_bar::Menu]) -> Drawn {
    let top = rows(rt, "main-menu");
    let (mut subs, mut nested) = (Vec::new(), Vec::new());
    for row in top.iter().filter(|row| ["File", "Edit", "Torrent", "View", "Window", "Help"].contains(&row.label.as_str())) {
        let key = click_row(rt, "main-menu", &row.label);
        let menu = format!("{key}-sub");
        let inside = rows(rt, &menu);
        // The bar's submenus in this menu that are enabled open on a click.
        let titles = bar.iter().filter(|m| m.name == row.label).flat_map(|m| &m.items).filter_map(|item| match item {
            Item::Submenu { title, enabled: true, .. } => Some(*title),
            _ => None,
        });
        for title in titles {
            let inner = click_row(rt, &menu, title);
            nested.push((row.label.clone(), title.to_owned(), rows(rt, &format!("{inner}-sub"))));
        }
        subs.push((row.label.clone(), inside));
    }
    (top, subs, nested)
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
        tap(&mut rt, crate::views::main_menu::BUTTON);
        assert!(main_open(&rt), "{state}: the main menu opens on a click");
        let (top, subs, nested) = main_menu(&mut rt, &bar);
        let names: Vec<&str> = top.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(names, ["File", "Edit", "Torrent", "View", "Window", "Settings…", "Quit Phantom"], "{state}");
        for (name, rows) in subs {
            let menu = bar.iter().find(|m| m.name == name).expect("a menu of the menu bar's");
            assert_eq!(rows, bar_rows(&menu.items), "{state}: {name}");
        }
        // The submenus in them: View ▸ Columns, View ▸ Sort By.
        let enabled = bar.iter().flat_map(|m| &m.items).filter(|i| matches!(i, Item::Submenu { enabled: true, .. })).count();
        assert_eq!(nested.len(), enabled, "{state}: every enabled submenu opened and compared");
        for (name, title, rows) in nested {
            let menu = bar.iter().find(|m| m.name == name).expect("a menu of the menu bar's");
            let own = menu.items.iter().find_map(|item| match item {
                Item::Submenu { title: t, items, .. } if *t == title => Some(items),
                _ => None,
            });
            let want: Vec<Row> = own
                .expect("a submenu of the menu bar's")
                .iter()
                .map(|own| Row {
                    label: own.title.clone(),
                    enabled: own.enabled,
                    hint: match own.keys {
                        Keys::None => None,
                        Keys::Matched(k) | Keys::Shown(k) => Some(k.hint()),
                    },
                })
                .collect();
            assert_eq!(rows, want, "{state}: {name} ▸ {title}");
        }
        let app = bar.iter().find(|m| m.name == "Phantom").unwrap();
        assert_eq!(top[5..], bar_rows(&app.items)[..], "{state}: the app menu's own");
        // Something in each state is greyed, and something isn't: the states reach both.
        assert!(bar.iter().flat_map(|m| bar_rows(&m.items)).any(|r| !r.enabled), "{state}: something greyed");
    }
}

/// A menu draws a gutter (a column for an icon or a ✓) only where one of its items shows one: the
/// main menu's top level (File, Edit…, Settings…, Quit) has none, nor have Edit ▸ and Window ▸,
/// whose items have no icon; Torrent ▸, File ▸ and View ▸ have theirs (#710).
#[test]
fn a_main_menu_has_a_gutter_only_where_an_item_shows_an_icon_or_a_check() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "Running")]), LAYOUTS[0], true);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let (top, gutter) = menu_lines(&rt, "main-menu");
    assert!(top.iter().all(|(_, icon)| !icon), "no icon at the top: {top:?}");
    assert!(!gutter, "no gutter at the top: {top:?}");
    for (menu, want) in [("Edit", false), ("Window", false), ("File", true), ("Torrent", true), ("View", true)] {
        let key = click_row(&mut rt, "main-menu", menu);
        let (lines, gutter) = menu_lines(&rt, &format!("{key}-sub"));
        assert_eq!(gutter, want, "{menu} ▸: {lines:?}");
        assert_eq!(lines.iter().any(|(_, icon)| *icon), want, "{menu} ▸ draws an icon: {lines:?}");
    }
}

/// ☰ ▸ Torrent shows each command's icon, the one the row menu shows for it: both read it from the
/// command's declaration (#710).
#[test]
fn the_main_menus_torrent_menu_shows_the_row_menus_icons() {
    use crate::commands::{Context, Focus};
    use crate::commands::{Offer, OnTorrents};
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "Running")]), LAYOUTS[0], true);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let key = click_row(&mut rt, "main-menu", "Torrent");
    let (lines, _) = menu_lines(&rt, &format!("{key}-sub"));
    assert!(lines.iter().all(|(_, icon)| *icon), "every item has its icon drawn: {lines:?}");

    let icons = |entries: &[Entry]| -> Vec<(String, Option<crate::ui::Icon>)> {
        entries
            .iter()
            .filter_map(|e| match e {
                Entry::Choice { id, icon, .. } | Entry::Disabled { id, icon, .. } | Entry::Sub { id, icon, .. } => {
                    Some((id.to_string(), *icon))
                }
                Entry::Separator => None,
            })
            .collect()
    };
    let every: Vec<(OnTorrents, Offer)> = OnTorrents::ALL.into_iter().map(|c| (c, Offer::Enabled)).collect();
    let row = icons(&crate::views::row_menu::entries(&every, &Context::empty(Which::Main, Focus::List), &[], None));
    let main = crate::views::main_menu::drawn(&rt.state);
    let Some(Entry::Sub { entries, .. }) = main.iter().find(|e| matches!(e, Entry::Sub { label, .. } if label == "Torrent")) else {
        panic!("no Torrent ▸")
    };
    let torrent = icons(entries);
    assert_eq!(torrent.len(), lines.len());
    for (id, icon) in &torrent {
        let (_, want) = row.iter().find(|(r, _)| r == id).unwrap_or_else(|| panic!("{id} in the row menu"));
        assert!(icon.is_some(), "{id} has an icon");
        assert_eq!(icon, want, "{id}: the row menu's icon");
    }
}

/// ☰ ▸ View ▸ Columns keeps its ✓ column: a check by each column shown, every label after it (#710).
#[test]
fn the_main_menus_columns_keep_their_check_column() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "Running")]), LAYOUTS[0], true);
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let view = click_row(&mut rt, "main-menu", "View");
    let columns = click_row(&mut rt, &format!("{view}-sub"), "Columns");
    let (lines, gutter) = menu_lines(&rt, &format!("{columns}-sub"));
    assert!(gutter, "a ✓ column: {lines:?}");
    let shown = rt.state.screen.drawn_columns.borrow().clone();
    for (label, icon) in &lines {
        let on = shown.iter().any(|c| c.title() == label);
        assert_eq!(*icon, on, "{label}: ticked as it's shown");
    }
}

/// Its picks do what the menu bar's do: Torrent ▸ Pause pauses the selection, a greyed item does
/// nothing, and Edit ▸ Undo, whose key the menu hands the window, takes the Remove back.
#[test]
fn a_pick_in_the_main_menu_runs_its_item() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "Running"), torrent(1, "Other")]), LAYOUTS[0], true);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let torrent_menu = click_row(&mut rt, "main-menu", "Torrent");
    click_row(&mut rt, &format!("{torrent_menu}-sub"), "Pause");
    assert!(!main_open(&rt), "a pick closes it");
    assert_eq!(find_torrent(&rt, 0).status, Status::Paused);
    assert_eq!(find_torrent(&rt, 1).status, Status::Downloading, "the selection's only");

    tap(&mut rt, crate::views::main_menu::BUTTON);
    let torrent_menu = click_row(&mut rt, "main-menu", "Torrent");
    // Cancel Check applies to no running torrent: left out, not greyed (#711).
    let labels: Vec<String> = rows(&rt, &format!("{torrent_menu}-sub")).into_iter().map(|r| r.label).collect();
    assert!(!labels.iter().any(|l| l == "Cancel Check"), "{labels:?}");
    assert!(main_open(&rt));

    press(&mut rt, Key::Escape, Mods::default());
    assert!(!main_open(&rt), "Escape closes it");
    shortcut(&mut rt, crate::commands::OnTorrents::Remove);
    assert!(rt.state.torrents.iter().all(|t| t.id != 0), "removed");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let edit = click_row(&mut rt, "main-menu", "Edit");
    let undo = rows(&rt, &format!("{edit}-sub")).into_iter().next().expect("Undo first").label;
    click_row(&mut rt, &format!("{edit}-sub"), &undo);
    // Until the torrent is back (the service answers a frame or two after the pick).
    for _ in 0..10 {
        if rt.state.torrents.iter().any(|t| t.id == 0) {
            break;
        }
        settle(&mut rt);
    }
    assert!(rt.state.torrents.iter().any(|t| t.id == 0), "back in the list by Edit ▸ {undo}");
}

/// A key the main menu shows, in any of its menus, runs its item and closes it, as the menu bar's
/// keys do while one of its menus is open (#612): Edit ▸ Copy's copies the selection's link, View ▸
/// Command Palette…'s opens the palette.
#[test]
fn a_key_the_main_menu_shows_runs_its_item_and_closes_it() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "A")]), LAYOUTS[0], true);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    assert!(main_open(&rt));
    shortcut(&mut rt, crate::commands::OnTorrents::CopyMagnet);
    assert_eq!(rt.copy_request.take().as_deref(), Some(format!("magnet:?xt=urn:btih:{:040x}&dn=A", 0).as_str()));
    assert!(!main_open(&rt), "the key closes it");

    tap(&mut rt, crate::views::main_menu::BUTTON);
    shortcut(&mut rt, crate::commands::InApp::Palette);
    assert!(!main_open(&rt), "the key closes it");
    assert!(rt.state.palette.is_open(), "the palette opens");
}

/// The Window submenu lists the windows the Mac's Window menu does: "Phantom" (the main window,
/// declared, also while it's closed) and, from AppKit's list of the app's windows, Settings while
/// it's open (`Desk::shown` is that list here). Picking Settings brings it to the front.
#[test]
fn the_main_menus_window_list_is_the_macs() {
    let mut d = desk(MemoryService::new());
    d.main.state.frame = Box::new(Linux::new());
    d.main.set_modifier_keys(true);
    d.settle();
    let mac = |d: &Desk| -> Vec<&'static str> {
        let mut windows = vec!["Phantom"];
        if d.shown().settings {
            windows.push("Settings");
        }
        windows
    };
    // The ☰'s Window submenu past Minimize and Zoom, with the menu closed again.
    let listed = |d: &mut Desk| -> Vec<String> {
        tap(&mut d.main, crate::views::main_menu::BUTTON);
        let key = click_row(&mut d.main, "main-menu", "Window");
        let labels: Vec<String> = rows(&d.main, &format!("{key}-sub")).into_iter().map(|r| r.label).collect();
        press(&mut d.main, Key::Escape, Mods::default());
        assert!(!main_open(&d.main), "closed again");
        assert_eq!(labels[..2], ["Minimize", "Zoom"], "the menu's own items first");
        labels[2..].to_vec()
    };
    assert_eq!(listed(&mut d), mac(&d), "Settings closed: Phantom only");
    d.main.update(|s, _| s.settings.post(|w, _| crate::model::settings::open(w)));
    d.settle();
    assert!(d.shown().settings);
    assert_eq!(listed(&mut d), mac(&d), "Settings open: Phantom and Settings");
    // Picked in the ☰ with the main window in front, Settings comes to the front.
    d.front(Which::Main);
    tap(&mut d.main, crate::views::main_menu::BUTTON);
    let window = click_row(&mut d.main, "main-menu", "Window");
    click_row(&mut d.main, &format!("{window}-sub"), "Settings");
    d.settle();
    assert_eq!(d.shown().front, Some(Which::Settings), "Settings is in front");
    d.close_button(Which::Settings);
    d.settle();
    assert_eq!(listed(&mut d), mac(&d), "Settings closed again");
}

/// F10 opens the main menu and closes it; so does Alt pressed and let go alone. Alt held for
/// another key opens nothing. On the Mac, with its menu bar, neither does anything.
#[test]
fn alt_and_f10_open_the_main_menu() {
    let mut rt = on_linux(MemoryService::new().with_torrents(vec![torrent(0, "a")]), LAYOUTS[0], true);
    let f10 = |rt: &mut Runtime<Phantom>| press(rt, Key::Function(10), Mods::default());
    f10(&mut rt);
    assert!(main_open(&rt), "F10 opens it");
    let focused = rt.elements().into_iter().find(|e| e.focused).map(|e| e.path);
    assert!(focused.is_some_and(|p| p.contains("main-menu")), "with the keyboard in it");
    f10(&mut rt);
    assert!(!main_open(&rt), "F10 again closes it");

    alt(&mut rt, true);
    assert!(!main_open(&rt), "not while Alt is down");
    alt(&mut rt, false);
    assert!(main_open(&rt), "a tap of Alt opens it");
    press(&mut rt, Key::Escape, Mods::default());
    assert!(!main_open(&rt));

    alt(&mut rt, true);
    press(&mut rt, Key::Text("f".into()), Mods { alt: true, ..Mods::default() });
    alt(&mut rt, false);
    assert!(!main_open(&rt), "Alt held for another key opens nothing");
    let ctrl = Mods { ctrl: true, cmd: true, ..Mods::default() };
    rt.key(KeyEvent { key: Key::Modifier { modifier: Modifier::AltLeft, pressed: true }, mods: Mods { alt: true, ..ctrl } });
    alt(&mut rt, false);
    assert!(!main_open(&rt), "nor Alt pressed with Ctrl held");

    let mut mac = app(MemoryService::new());
    mac.state.frame = Box::new(Mac);
    mac.set_modifier_keys(true);
    settle(&mut mac);
    assert!(element(&mac, crate::views::main_menu::BUTTON).is_none(), "no ☰ on the Mac");
    f10(&mut mac);
    alt(&mut mac, true);
    alt(&mut mac, false);
    assert_eq!(mac.state.menu, Menu::Closed, "the Mac's menus are the menu bar's");
}

/// Alt+Tab: Rune releases the held Alt as the window loses focus, which is no tap. Nor is a click
/// between Alt's press and its release, nor the right Alt (AltGr).
#[test]
fn alt_released_by_losing_focus_a_click_or_altgr_opens_nothing() {
    let new = || on_linux(MemoryService::new().with_torrents(vec![torrent(0, "a")]), LAYOUTS[0], true);

    // The window loses focus with Alt down; Rune then releases the held Alt (`FocusLost`), which
    // reaches `on_key` as a release of Alt.
    let mut rt = new();
    alt(&mut rt, true);
    rt.window_focus(false);
    settle(&mut rt);
    alt(&mut rt, false);
    assert!(!main_open(&rt), "Alt+Tab: the window lost focus between Alt's press and release");
    rt.window_focus(true);
    settle(&mut rt);
    alt(&mut rt, true);
    alt(&mut rt, false);
    assert!(main_open(&rt), "a tap of Alt after the window is back still opens it");

    // winit's order on Wayland when the window loses focus with Alt held: the modifiers go empty
    // (Rune infers Alt's release from that), then the focus is lost. (X11 sends Alt's key-up
    // between the two; Rune takes that for a real release, so there it is a tap.)
    use rune::{PhysicalInput, PhysicalKeyCode};
    let alt_key = |pressed: bool| PhysicalInput::Key {
        key: PhysicalKeyCode::AltLeft,
        mods: Mods { alt: pressed, ..Mods::default() },
        pressed,
        repeat: false,
        text: None,
        consumed_mods: Default::default(),
    };
    // A host reports the modifiers' flags as well as the key: Rune sees a flag turn off.
    let alt_down = |rt: &mut Runtime<Phantom>| {
        rt.physical_input(PhysicalInput::Modifiers(Mods { alt: true, ..Mods::default() }));
        rt.physical_input(alt_key(true));
    };
    let mut rt = new();
    alt_down(&mut rt);
    settle(&mut rt);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    rt.window_focus(false);
    settle(&mut rt);
    assert!(!main_open(&rt), "Wayland: Alt+Tab (modifiers empty, then the focus lost) opens nothing");

    // A release Rune inferred from the modifiers going empty, with no focus loss after it, is no
    // tap either (`Tx::key_inferred`).
    let mut rt = new();
    alt_down(&mut rt);
    settle(&mut rt);
    rt.physical_input(PhysicalInput::Modifiers(Mods::default()));
    settle(&mut rt);
    assert!(!main_open(&rt), "an inferred release of Alt opens nothing");

    // A tap of Alt as a host sends it, Alt's key-up itself, still opens the menu.
    let mut rt = new();
    alt_down(&mut rt);
    settle(&mut rt);
    rt.physical_input(alt_key(false));
    settle(&mut rt);
    assert!(main_open(&rt), "a physical tap of Alt opens it");

    // A click on the list between the press and the release.
    let mut rt = new();
    alt(&mut rt, true);
    tap(&mut rt, "rows/0");
    alt(&mut rt, false);
    assert!(!main_open(&rt), "Alt, a click, then Alt released: no tap");

    // AltGr is the right Alt on many layouts.
    let mut rt = new();
    let gr = |rt: &mut Runtime<Phantom>, pressed| {
        let mods = Mods { alt: pressed, ..Mods::default() };
        rt.key(KeyEvent { key: Key::Modifier { modifier: Modifier::AltRight, pressed }, mods });
        settle(rt);
    };
    gr(&mut rt, true);
    gr(&mut rt, false);
    assert!(!main_open(&rt), "the right Alt opens nothing");
}

/// F10 and a tap of Alt leave a clash dialog alone: opening the main menu would hide it. The palette
/// stays too.
#[test]
fn f10_and_alt_leave_the_clash_dialog_and_the_palette_up() {
    let service =
        MemoryService::new().with_torrents(vec![torrent(0, "A"), torrent(1, "B"), torrent(2, "C")]).moves_take(2.0).holding("/Films");
    let mut rt = on_linux(service, LAYOUTS[0], true);
    rt.update(|s, _| crate::model::moving::start(s, vec![0, 1, 2], proto::platform::test_path("/Films")));
    settle(&mut rt);
    assert!(rt.state.moving.dialog().is_some() && !rt.state.moving.idle(), "a Move waits on the clash dialog");

    press(&mut rt, Key::Function(10), Mods::default());
    alt(&mut rt, true);
    alt(&mut rt, false);
    assert!(rt.state.moving.dialog().is_some() && !rt.state.moving.idle(), "F10 and Alt: the dialog and the Move survive");
    assert_eq!(rt.state.menu, Menu::Closed, "and no menu opens over it");

    // Answered (nothing left to ask), the palette is the modal.
    rt.update(|s, _| s.moving = Default::default());
    // The primary key: ⌘ on the Mac, Ctrl as Rune reports it elsewhere.
    press(&mut rt, Key::Command('p'), Mods { cmd: true, ctrl: cfg!(not(target_os = "macos")), ..Mods::default() });
    assert!(rt.state.palette.is_open(), "the palette is up");
    press(&mut rt, Key::Function(10), Mods::default());
    alt(&mut rt, true);
    alt(&mut rt, false);
    assert!(rt.state.palette.is_open() && rt.state.menu == Menu::Closed, "F10 and Alt leave the palette up");
}

/// The band at every GNOME layout, both Tones, at the default size and the 640 pt minimum: the
/// window buttons' room holds nothing of Phantom's, the main menu sits at the other end, the
/// toolbar between, nothing overlapping or cut, the field's placeholder the longest of `PLACEHOLDERS` that fits (the last, cut with "…", where none does; the harness can't see drawn truncation, so the choice is what's checked), and room to drag the
/// window either side of the field.
#[test]
fn the_band_fits_whole_wherever_the_window_buttons_are() {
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
                let controls = [crate::views::main_menu::BUTTON, "magnet-field", "add-focus", "add-file"];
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
                // The field in the window's middle at every width; where its placeholder doesn't fit
                // whole it's cut with "…" (the longest that fits is chosen, the shortest cut).
                let middle = (field[0] + add_file[0] + add_file[2]) / 2.0;
                if field[2] >= crate::views::toolbar::FIELD_MAX - 0.5 {
                    assert!((middle - w / 2.0).abs() < 1.0, "{at}: the block in the window's middle: {field:?} {add_file:?}");
                } else {
                    let (left, right) = (rect(&rt, "band-left"), rect(&rt, "band-right"));
                    assert!(
                        left[2] < DRAG_MIN + 1.0 && right[2] < DRAG_MIN + 1.0,
                        "{at}: a short field takes the room: {left:?} {right:?}"
                    );
                }
            }
        }
    }
}

/// The Linux adapter reads what Rune's frame takes of the band: buttons at the left as the
/// leading inset, at the right as the trailing one, the ☰ at the other end.
#[test]
fn the_linux_frame_reads_the_buttons_side_from_rune() {
    for layout in LAYOUTS {
        let rt = on_linux(MemoryService::new(), layout, true);
        let band = rect(&rt, "toolbar");
        let menu = rect(&rt, crate::views::main_menu::BUTTON);
        let buttons = Still::gnome(layout).buttons;
        assert!(toward(menu, band, buttons.side.other()), "{layout}: ☰ {menu:?} on the side away from the buttons");
    }
}

/// Windows' three buttons, as wide as Rune's (138 points at any zoom), at the right: the toolbar whole beside them, in every style, in
/// the smallest window too, and the ☰ at the other end. In full screen there are none.
#[test]
fn in_every_style_the_band_fits_whole_beside_windows_buttons() {
    for style in styles().iter().chain(begun()).copied() {
        for dark in [true, false] {
            let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]), dark);
            rt.state.frame = Box::new(Windows);
            rt.update(|s, _| s.looks.borrow_mut().set(Appearance::of(dark), ThemeHalf::defaults(style)));
            for buttons in [138.0, 0.0] {
                let mut insets = rune::ChromeInsets::default();
                insets.trailing = buttons;
                rt.set_chrome_insets(insets);
                for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
                    resize(&mut rt, w, h);
                    let at = format!("{} at {w}, buttons {buttons} ({})", style.id(), if dark { "dark" } else { "light" });
                    let controls = [crate::views::main_menu::BUTTON, "magnet-field", "add-focus", "add-file"].map(|k| rect(&rt, k));
                    for pair in controls.windows(2) {
                        assert!(pair[0][0] + pair[0][2] <= pair[1][0] + 0.5, "{at}: one after another: {controls:?}");
                    }
                    let [menu, .., last] = controls;
                    assert!(menu[0] >= 0.0 && last[0] + last[2] <= w - buttons + 0.5, "{at}: clear of the buttons: {controls:?}");
                }
            }
        }
    }
}

/// Whether `menu` lies in `band`'s `side` half.
fn toward(menu: [f32; 4], band: [f32; 4], side: Side) -> bool {
    match side {
        Side::Left => menu[0] < band[2] / 2.0,
        Side::Right => menu[0] > band[2] / 2.0,
    }
}

/// Where the compositor keeps its own frame (KDE, sway, Hyprland, X11), Rune reports no insets and no
/// titlebar height: the band holds no window buttons, nothing is kept for them, the ☰ is at its
/// start and the toolbar between it and the window's right edge, at the default size and the
/// minimum, in both Tones, the field in the window's middle.
#[test]
fn with_the_systems_frame_the_band_has_no_buttons_and_the_menu_at_its_start() {
    for dark in [true, false] {
        let mut rt = app_in(MemoryService::new().with_torrents(vec![torrent(0, "a")]), dark);
        rt.state.frame = Box::new(Linux::new());
        rt.set_modifier_keys(true);
        rt.set_chrome_insets(rune::ChromeInsets::default());
        settle(&mut rt);
        for (w, h) in [(960.0, 600.0), (640.0, 320.0)] {
            resize(&mut rt, w, h);
            let at = format!("{w} ({})", if dark { "dark" } else { "light" });
            let band = rect(&rt, "toolbar");
            let menu = rect(&rt, crate::views::main_menu::BUTTON);
            assert!(menu[0] < 40.0, "{at}: ☰ at the band's start: {menu:?}");
            let controls = [crate::views::main_menu::BUTTON, "magnet-field", "add-focus", "add-file"];
            let rects: Vec<[f32; 4]> = controls.iter().map(|k| rect(&rt, k)).collect();
            for (key, r) in controls.iter().zip(&rects) {
                assert!(
                    r[0] >= 0.0 && r[0] + r[2] <= w + 0.5 && r[1] >= 0.0 && r[1] + r[3] <= band[3] + 0.5,
                    "{at}: {key} {r:?} in the band"
                );
                for (other, o) in controls.iter().zip(&rects) {
                    assert!(key == other || !overlap(*r, *o), "{at}: {key} {r:?} over {other} {o:?}");
                }
            }
            // Nothing kept at the right edge for buttons: only the band's own margin (under 24 pt; the
            // buttons' room is over 40).
            let right = rect(&rt, "band-right");
            assert!(right[0] + right[2] >= w - 24.0 && right[2] >= DRAG_MIN - 0.5, "{at}: the band runs to the edge: {right:?}");
            let (field, add_file) = (rects[1], rects[3]);
            let middle = (field[0] + add_file[0] + add_file[2]) / 2.0;
            if field[2] >= crate::views::toolbar::FIELD_MAX - 0.5 {
                assert!((middle - w / 2.0).abs() < 1.0, "{at}: the block in the window's middle: {field:?} {add_file:?}");
            } else {
                assert!(right[2] < DRAG_MIN + 1.0, "{at}: a short field takes the room: {right:?}");
            }
        }
    }
}

/// Full screen: Rune reports no insets, with its own frame too. The ☰ stays on the side away from
/// where the buttons are (come back to when it ends), not at the left whatever the layout.
#[test]
fn the_menu_keeps_its_side_in_full_screen() {
    for layout in LAYOUTS {
        let mut rt = on_linux(MemoryService::new(), layout, true);
        let buttons = Still::gnome(layout).buttons;
        let before = rect(&rt, crate::views::main_menu::BUTTON);
        // Full screen: no insets, the titlebar's height kept.
        let mut full = rune::ChromeInsets::default();
        full.height = crate::style::phantom::spacing().toolbar;
        rt.set_chrome_insets(full);
        settle(&mut rt);
        let band = rect(&rt, "toolbar");
        let menu = rect(&rt, crate::views::main_menu::BUTTON);
        assert!(toward(menu, band, buttons.side.other()), "{layout}: ☰ {menu:?} still away from where the buttons are");
        // Out of full screen again: the buttons are back, the ☰ where it was.
        let mut back = rune::ChromeInsets::default();
        match buttons.side {
            Side::Left => back.leading = buttons.width,
            Side::Right => back.trailing = buttons.width,
        }
        back.height = full.height;
        rt.set_chrome_insets(back);
        settle(&mut rt);
        assert_eq!(rect(&rt, crate::views::main_menu::BUTTON), before, "{layout}: ☰ where it was");
    }
}

/// The Mac's band is as it was before the band seam: its controls where master drew them, with
/// the traffic lights in (67 pt) and in full screen, at the default size and the minimum. The
/// figures are the block centred in the window where the field is at its widest, and the field taking all the room at the minimum (#1255).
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
            [79.0, 0.0, 92.5, 40.0],
            [177.5, 6.0, 460.0, 28.0],
            [643.5, 8.0, 49.25, 24.0],
            [698.75, 8.0, 83.75, 24.0],
            [788.5, 0.0, 159.5, 40.0],
        ],
        [
            [12.0, 0.0, 159.5, 40.0],
            [177.5, 6.0, 460.0, 28.0],
            [643.5, 8.0, 49.25, 24.0],
            [698.75, 8.0, 83.75, 24.0],
            [788.5, 0.0, 159.5, 40.0],
        ],
        [
            [79.0, 0.0, 12.0, 40.0],
            [97.0, 6.0, 368.25, 28.0],
            [471.25, 8.0, 49.25, 24.0],
            [526.25, 8.0, 83.75, 24.0],
            [616.0, 0.0, 12.0, 40.0],
        ],
    ];
    assert_eq!(seen, master.map(|r| r.to_vec()).to_vec());
    assert!(element(&rt, crate::views::main_menu::BUTTON).is_none(), "no main menu on the Mac");
}

/// ☰ ▸ Torrent: a press on a greyed item that says why shows its reason as a tooltip under it, as a greyed
/// button does; the menu stays open. (The Mac's menu bar can't: AppKit gives a greyed item no click.)
#[test]
fn a_press_on_a_greyed_main_menu_item_shows_why() {
    let reason = proto::Unavailable::DriveNotConnected { name: "MyDisk".into() };
    let service = MemoryService::new()
        .with_torrents(vec![torrent(0, "Running")])
        .at(0.0, crate::service::DiskChange::DestinationGone { id: 0, reason });
    let mut rt = on_linux(service, LAYOUTS[0], true);
    wait(&mut rt, 0.5);
    tap(&mut rt, "rows/0");
    tap(&mut rt, crate::views::main_menu::BUTTON);
    let key = click_row(&mut rt, "main-menu", "Torrent");
    settle(&mut rt);
    let main = crate::views::main_menu::drawn(&rt.state);
    let Some(Entry::Sub { entries, .. }) = main.iter().find(|e| matches!(e, Entry::Sub { label, .. } if label == "Torrent")) else {
        panic!("no Torrent ▸")
    };
    let (id, why) = entries
        .iter()
        .find_map(|e| match e {
            Entry::Disabled { id, why: Some(why), .. } => Some((id.to_string(), why.clone())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("a greyed item that says why, after {key}"));
    let note = format!("{}-note", crate::ui::off_key("main-menu", &id));
    let note = format!("{note}-content");
    let shown = |rt: &Runtime<Phantom>| rt.elements().iter().any(|e| !e.exiting && e.key.as_deref() == Some(note.as_str()));
    assert!(!shown(&rt));
    tap(&mut rt, &crate::ui::off_key("main-menu", &id));
    assert_eq!(rt.state.screen.menu_off.as_deref(), Some(id.as_str()));
    assert!(shown(&rt), "its reason shows: {why:?}");
    assert_eq!(rt.state.menu, Menu::Open(Open::Main), "the menu stays open");
}

/// Settings' tabs end before Windows' buttons in every style, in its smallest window too, and stay in the middle where they can.
#[cfg(windows)]
#[test]
fn settings_tabs_are_clear_of_windows_buttons() {
    for style in styles().iter().chain(begun()).copied() {
        let mut d = desk(MemoryService::new());
        for half in Appearance::BOTH {
            d.main.state.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
        crate::model::settings::open(&mut d.settings.state);
        let mut insets = rune::ChromeInsets::default();
        insets.trailing = 138.0;
        d.settings.set_chrome_insets(insets);
        for (w, h) in [(480.0, 320.0), (600.0, 460.0), (900.0, 460.0)] {
            d.settings.set_viewport((w, h), 2.0);
            d.settle();
            d.settle();
            let [x, _, wide, _] = d.settings.elements().iter().find(|e| e.key.as_deref() == Some("settings-tabs")).expect("the tabs").rect;
            assert!(x >= 0.0 && x + wide <= w - 138.0, "{} at {w}: {x} to {}", style.id(), x + wide);
            let middle = (w - wide) / 2.0;
            assert!(x <= middle + 0.5 && (w < 900.0 || x >= middle - 0.5), "{} at {w}: {x}, the middle is {middle}", style.id());
        }
    }
}
