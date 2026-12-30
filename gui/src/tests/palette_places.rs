//! What ⌘P lists in every place (#1685), as the agreed table reads: what's listed as soon as it opens,
//! and what's listed only once one of its trigger words is typed. Each place names everything, so a
//! new entry fails here until it has its row. Then those words themselves, Torrent list columns… by the keyboard,
//! and that nothing picked anywhere replaces a sheet over Settings.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::changes::Target;
use crate::commands::{InApp, Sheet};
use crate::model::palette::{self, Entry, Group, Host};
use crate::model::settings::customize;
use crate::model::settings::{self as st, AppIcon, Side, Tab, themes};
use crate::notice::Notice;
use crate::style::icon::Tint;
use crate::style::saved::{Name, Saved, SavedTheme};
use crate::style::setting::{Rgb, Value};
use crate::style::theme::{Appearance, Looks, Theme};

const BLUE: Rgb = Rgb::Srgb([0x33, 0x66, 0xff]);

/// Both windows over an album and a film. Everything has something to act on: the album is selected, a
/// torrent was removed, there's a notice, the zoom is 110 %, a theme is saved as Night, the current
/// theme is off its defaults.
fn everything() -> Desk {
    let mut d = desk(with_an_album().with_torrents(vec![torrent(2, "Film"), torrent(3, "Gone")]));
    d.settings.state.app_icon = AppIcon::new(Some(super::settings::manifest()), None, Looks::default().app_icons(), |_| {});
    d.main.set_viewport((960.0, 900.0), 2.0);
    d.settings.set_viewport((600.0, 900.0), 2.0);
    d.settle();
    tap(&mut d.main, "rows/3");
    d.key(shortcuts::keys(OnTorrents::Remove)[0].event());
    d.settle();
    tap(&mut d.main, "rows/1");
    d.settle();
    d.main.update(|s, tx| {
        s.bar.tell(Notice::warning("Something happened"));
        tx.blur();
    });
    d.main.state.zoom.borrow_mut().step(crate::model::zoom::Step::In);
    d.settings.update(|s, _| st::open(s));
    d.wait(0.5);
    d.settings.update(|s, _| {
        let theme = st::with_style_value(Theme::fresh(), Side::Both, "corners", Value::Choice("round"));
        s.saved = Saved::new(vec![SavedTheme { name: Name::parse("Night").unwrap(), theme }], |_: &[SavedTheme]| {});
    });
    d.settle();
    d
}

fn cmd(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods { cmd: true, ..Default::default() } }
}

fn press(d: &mut Desk, key: Key) {
    d.key(KeyEvent { key, mods: Mods::default() });
    d.settle();
}

/// ⌘P in `window`, then `text`.
fn search(d: &mut Desk, window: Which, text: &str) {
    d.front(window);
    d.key(shortcuts::keys(InApp::Palette)[0].event());
    d.settle();
    for c in text.chars() {
        d.key(KeyEvent { key: Key::Text(c.to_string()), mods: Mods::default() });
    }
    d.settle();
}

fn close_palette(d: &mut Desk) {
    d.main.update(|s, _| palette::close(s));
    d.settings.update(|s, _| palette::close(s));
    d.settle();
}

fn is_open(d: &Desk, window: Which) -> bool {
    match window {
        Which::Main => d.main.state.palette.is_open(),
        Which::Settings => d.settings.state.palette.is_open(),
    }
}

fn listed(d: &Desk, window: Which) -> Vec<Entry> {
    match window {
        Which::Main => palette::listed(&d.main.state),
        Which::Settings => palette::listed(&d.settings.state),
    }
}

fn labels(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.label.as_str()).collect()
}

/// What `window`'s palette lists for `text`, the palette closed again.
fn found(d: &mut Desk, window: Which, text: &str) -> Vec<String> {
    search(d, window, text);
    assert!(is_open(d, window), "⌘P always opens");
    let found = listed(d, window).into_iter().map(|e| e.label).collect();
    close_palette(d);
    found
}

/// `window`'s palette lists `at_once` as it opens, and `triggered` only once typed: nothing else.
#[track_caller]
fn lists(d: &mut Desk, window: Which, place: &str, at_once: &[&str], triggered: &[&str]) {
    search(d, window, "");
    assert!(is_open(d, window), "{place}: ⌘P always opens");
    let opened = listed(d, window);
    let all = match window {
        Which::Main => palette::entries(&d.main.state),
        Which::Settings => palette::entries(&d.settings.state),
    };
    close_palette(d);
    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    let want = |names: &[&str]| sorted(names.iter().map(|n| (*n).to_owned()).collect());
    let of = |entries: Vec<&Entry>| sorted(entries.into_iter().map(|e| e.label.clone()).collect());
    assert_eq!(of(opened.iter().collect()), want(at_once), "{place}: listed at once");
    assert_eq!(of(all.iter().filter(|e| !e.triggers.is_empty()).collect()), want(triggered), "{place}: listed once typed");
    assert_eq!(of(all.iter().filter(|e| e.triggers.is_empty()).collect()), want(at_once), "{place}: nothing else");
}

/// The app's, the same in both windows: at once, over any sheet.
const APP: [&str; 8] =
    ["Add file…", "Dismiss all notices", "Sort by…", client::display::app::columns(), "Zoom In", "Zoom Out", "Actual Size", "Undo Remove"];
/// What would replace a sheet, so listed only with none open.
const APP_NO_SHEET: [&str; 3] = ["Themes", "Edit…", "App icon…"];
/// The pages and switches, and each saved theme's editor.
const PAGES: [&str; 6] = ["General", "Network", "Appearance", "Keep awake", "UPnP", "Edit Night…"];
/// The selected album's.
const TORRENT: [&str; 12] = [
    "Pause",
    "Check",
    "Open",
    "Move to…",
    "Rename…",
    "Copy name",
    "Copy path",
    "Copy info hash",
    "Copy magnet link",
    "Remove (keep files)",
    "Delete (files to the Trash)",
    REVEAL,
];

fn join(groups: &[&[&'static str]]) -> Vec<&'static str> {
    groups.concat()
}

/// | Where | At once | Only after typing |
/// |---|---|---|
/// | Main window, the selected torrent | its commands | the details' tabs not in sight |
/// | Main window, the selected file | its commands | its priorities |
/// | Main window, the app | Add file…, Undo, Dismiss all, Sort by…, Torrent list columns…, the zoom, Themes, the current theme's editor, App icon…, Settings… | |
/// | Main window and Settings | | the pages, Keep awake, UPnP, each saved theme's editor |
#[test]
fn the_main_window_lists() {
    let mut d = everything();
    let app = join(&[&APP, &APP_NO_SHEET, &["Settings…"]]);
    lists(&mut d, Which::Main, "a torrent", &join(&[&TORRENT, &app]), &join(&[&PAGES, &["Show Info"]]));
    d.main.update(|s, _| s.prefs.set_tab(crate::model::layout::PaneTab::Info));
    d.settle();
    lists(&mut d, Which::Main, "a torrent, Info in sight", &join(&[&TORRENT, &app]), &join(&[&PAGES, &["Show Files"]]));
    d.main.update(|s, _| s.prefs.set_tab(crate::model::layout::PaneTab::Files));
    d.settle();
    tap(&mut d.main, "files/viewport/rows/0");
    let files = ["Open", REVEAL, "Rename…", "Move to Folder…", "Copy file name", "Copy file path", "Move to Trash"];
    let priorities = ["Priority: High", "Priority: Normal", "Priority: Low", "Priority: Off"];
    d.main.update(|s, _| crate::model::look_at_file(s));
    d.settle();
    lists(&mut d, Which::Main, "a file", &join(&[&TORRENT, &files, &app]), &join(&[&PAGES, &["Show Info"], &priorities]));
    d.main.update(|s, _| s.table.clear_selection());
    d.settle();
    lists(&mut d, Which::Main, "nothing selected", &app, &PAGES);
}

/// | Where | At once | Only after typing |
/// |---|---|---|
/// | Settings, the app | the app's commands | |
/// | Main window and Settings | | the pages, Keep awake, UPnP, each saved theme's editor |
/// | Settings | | the page's own buttons |
#[test]
fn settings_lists() {
    let mut d = everything();
    let app = join(&[&APP, &APP_NO_SHEET]);
    for tab in [Tab::General, Tab::Network] {
        d.settings.update(|s, _| st::show_tab(s, tab));
        d.settle();
        lists(&mut d, Which::Settings, tab.label(), &app, &PAGES);
    }
    d.settings.update(|s, _| st::show_tab(s, Tab::Appearance));
    d.settle();
    lists(&mut d, Which::Settings, "Appearance", &app, &join(&[&PAGES, &["Save as…", "Edit App icon…"]]));
    d.settings.update(|s, _| themes::save_as(s));
    d.settle();
    lists(&mut d, Which::Settings, "Save as… open", &app, &join(&[&PAGES, &["Edit App icon…"]]));
}

/// A sheet over Settings, and what it takes to have one with something in it to lose.
type Open = fn(&mut Desk);

const SHEETS: [(&str, Sheet, Open); 4] = [
    ("the current theme's sheet", Sheet::Theme, |d| {
        d.settings.update(|s, _| themes::edit_active(s));
        d.settle();
        d.settings.update(|s, _| st::set_style(s, Side::Both, "corners", Value::Choice("round")));
    }),
    ("a saved theme's sheet", Sheet::Theme, |d| {
        d.settings.update(|s, _| themes::edit(s, 0));
        d.settle();
        d.settings.update(|s, _| st::set_style(s, Side::Both, "corners", Value::Choice("square")));
    }),
    ("the App icon's sheet", Sheet::AppIcon, |d| d.settings.update(st::show_icons)),
    ("Customize", Sheet::Customize, |d| {
        d.settings.update(|s, _| {
            s.app_icon.set_tint("phantom", Appearance::Light, "tile", Tint::Color(Rgb::Srgb([0; 3])));
            customize::open(s);
            s.app_icon.set_tint("phantom", Appearance::Light, "tile", Tint::Color(BLUE));
        });
    }),
];

fn open_sheet(d: &mut Desk, open: Open) {
    d.front(Which::Settings);
    d.settings.update(|s, _| st::close_over(s));
    d.settle();
    d.settings.update(|s, _| st::show_tab(s, Tab::Appearance));
    open(d);
    d.settle();
}

/// What the open sheet is of, and what was done in it.
fn kept(d: &Desk) -> (Sheet, Option<Target>, Theme, Theme, Tint) {
    let s = &d.settings.state;
    let target = s.sheet.as_ref().and_then(|sheet| sheet.target().cloned());
    let edited = match &target {
        Some(Target::Saved(name)) => s.saved.get(name).expect("the theme").theme.clone(),
        _ => Theme::fresh(),
    };
    let current = s.looks.borrow().theme().clone();
    (s.context().sheet, target, edited, current, s.app_icon.tint("phantom", Appearance::Light, "tile"))
}

/// | Where | At once | Only after typing |
/// |---|---|---|
/// | A theme's or the App icon's sheet | the app's commands that don't close it | Done, Cancel, Restore Defaults, Add image… |
/// | Main window, while one's open | the same commands, and the selection's | |
#[test]
fn a_sheet_lists() {
    let mut d = everything();
    let app: Vec<&str> = APP.iter().copied().filter(|n| *n != "Undo Remove").collect();
    for (place, sheet, open) in SHEETS {
        open_sheet(&mut d, open);
        assert_eq!(d.settings.state.context().sheet, sheet, "{place}");
        // A theme picked would replace what a theme's sheet edits; under the App icon's it's left.
        let themes: &[&str] = if sheet == Sheet::Theme { &[] } else { &["Themes"] };
        // ⌘Z in a sheet takes back only the sheet's own steps.
        let title = crate::changes::can_undo(&d.main.state).then(|| crate::changes::menu_title(&d.main.state));
        let undo: Vec<&str> = title.iter().map(|title| title.as_str()).collect();
        let buttons: &[&str] = match sheet {
            Sheet::AppIcon => &["Done", "Add image…"],
            _ => &["Done", "Cancel", "Restore Defaults"],
        };
        lists(&mut d, Which::Settings, place, &[&app, themes, &undo].concat(), buttons);
        let main = found(&mut d, Which::Main, "");
        for gone in ["Edit…", "App icon…"] {
            assert!(!main.iter().any(|n| n == gone), "{place}, main window: {gone} would replace the sheet: {main:?}");
        }
        assert_eq!(main.iter().any(|n| n == "Themes"), sheet != Sheet::Theme, "{place}: {main:?}");
        assert!(main.iter().any(|n| n == "Pause") && main.iter().any(|n| n == "Settings…"), "{place}: {main:?}");
        for typed in ["general", "network", "appearance", "awake", "upnp", "night"] {
            let under = found(&mut d, Which::Main, typed);
            assert!(!under.iter().any(|n| PAGES.contains(&n.as_str())), "{place}, main window, {typed:?}: {under:?}");
        }
    }
}

/// Any one of an entry's trigger words lets it in, and every word typed still has to match something of it.
/// No typos: a trigger is typed as it is.
#[test]
fn any_one_trigger_word_lets_an_entry_in() {
    let mut d = everything();
    tap(&mut d.main, "files/viewport/rows/0");
    let has = |d: &mut Desk, typed: &str, want: &[&str]| {
        let found = found(d, Which::Main, typed);
        for name in want {
            assert!(found.iter().any(|n| n == name), "{typed:?} finds {name}: {found:?}");
        }
        found
    };
    let none = |d: &mut Desk, typed: &str, not: &[&str]| {
        let found = found(d, Which::Main, typed);
        assert!(!found.iter().any(|n| not.contains(&n.as_str())), "{typed:?} finds none of {not:?}: {found:?}");
    };
    let priorities = ["Priority: High", "Priority: Normal", "Priority: Low", "Priority: Off"];
    has(&mut d, "off", &["Priority: Off"]);
    none(&mut d, "off", &priorities[..3]);
    has(&mut d, "high", &["Priority: High"]);
    none(&mut d, "high", &priorities[1..]);
    has(&mut d, "priority", &priorities);
    has(&mut d, "skip", &["Priority: Off"]);
    has(&mut d, "awake", &["Keep awake"]);
    has(&mut d, "sleep", &["Keep awake"]);
    for typed in ["settings", "preferences", "options"] {
        has(&mut d, typed, &["General", "Network", "Appearance"]);
    }
    has(&mut d, "info", &["Show Info"]);
    has(&mut d, "night", &["Edit Night…"]);
    none(&mut d, "edit", &["Edit Night…"]);
    none(&mut d, "awake zzz", &["Keep awake"]);
    none(&mut d, "priority zzz", &priorities);
    none(&mut d, "aweke", &["Keep awake"]);
    none(&mut d, "netwrok", &["Network"]);
    has(&mut d, "keep awake", &["Keep awake"]);
    // Its own words from a word's start only, unlike a torrent's name.
    none(&mut d, "ren", &["General", "Network", "Appearance"]);
}

/// The entries of a tab of the details: the tab comes into sight, the pane opened if it was collapsed.
#[test]
fn show_info_shows_the_tab_and_opens_a_collapsed_pane() {
    let mut d = everything();
    d.main.set_viewport((960.0, 260.0), 2.0);
    d.settle();
    assert!(!d.main.state.screen.pane_tabbed.get(), "collapsed in so short a window");
    // A keyword of the tab's: off macOS "show files" also finds "Show in Files", which is listed first.
    search(&mut d, Which::Main, "contents");
    press(&mut d, Key::Enter);
    d.settle();
    assert!(d.main.state.screen.pane_tabbed.get(), "opened");
    assert_eq!(d.main.state.prefs.tab(), crate::model::layout::PaneTab::Files);
    search(&mut d, Which::Main, "show info");
    press(&mut d, Key::Enter);
    assert_eq!(d.main.state.prefs.tab(), crate::model::layout::PaneTab::Info);
    assert!(found(&mut d, Which::Main, "show info").is_empty(), "it's in sight");
}

/// Sort by… from Settings is the main window's palette at its columns.
#[test]
fn sort_by_from_settings_opens_in_the_main_window() {
    let mut d = everything();
    search(&mut d, Which::Settings, "sort by");
    press(&mut d, Key::Enter);
    d.settle();
    assert!(!is_open(&d, Which::Settings) && is_open(&d, Which::Main));
    assert_eq!(d.shown().front, Some(Which::Main));
    assert!(labels(&listed(&d, Which::Main)).contains(&"Name"), "{:?}", labels(&listed(&d, Which::Main)));
    press(&mut d, Key::Enter);
    assert!(d.main.state.table.sort().is_some(), "sorted");
}

/// What the focus is on in the main window.
fn focused_item(d: &Desk) -> Option<String> {
    d.main.elements().into_iter().find(|e| e.focused && !e.exiting && e.path.contains("columns-menu")).and_then(|e| e.label)
}

/// Torrent list columns… opens the header's menu in the main window with its first column focused, so ↓, Return
/// and Escape work it, from either window.
#[test]
fn columns_opens_the_menu_for_the_keyboard_from_either_window() {
    for from in [Which::Main, Which::Settings] {
        let mut d = everything();
        search(&mut d, from, "columns");
        assert_eq!(labels(&listed(&d, from))[0], client::display::app::columns(), "{from:?}");
        press(&mut d, Key::Enter);
        d.settle();
        assert_eq!(d.shown().front, Some(Which::Main), "{from:?}");
        assert!(!is_open(&d, Which::Main) && !is_open(&d, Which::Settings), "{from:?}: the palette is gone");
        let first = focused_item(&d);
        let columns: Vec<_> = d.main.state.prefs.order().columns().to_vec();
        assert_eq!(first.as_deref(), Some(columns[0].title()), "{from:?}: the first column has the focus");
        press(&mut d, Key::Down);
        assert_eq!(focused_item(&d).as_deref(), Some(columns[1].title()), "{from:?}: ↓ moves");
        press(&mut d, Key::Enter);
        assert!(d.main.state.prefs.hidden().contains(&columns[1]), "{from:?}: Return unticks it");
        assert!(focused_item(&d).is_some(), "{from:?}: the menu stays");
        press(&mut d, Key::Enter);
        assert!(!d.main.state.prefs.hidden().contains(&columns[1]), "{from:?}: and ticks it again");
        press(&mut d, Key::Escape);
        assert!(focused_item(&d).is_none() && !d.main.state.menu.is_open(), "{from:?}: Escape closes it");
    }
}

/// Every entry either window's palette lists over a sheet, picked by Return and by ⌘Return: the
/// sheet and what was done in it stay. But its own buttons, and Undo, which say what they do.
#[test]
fn nothing_picked_replaces_a_sheet() {
    let mut d = everything();
    let ends = ["Done", "Cancel", "Restore Defaults"];
    for (place, _, open) in SHEETS {
        for window in [Which::Main, Which::Settings] {
            open_sheet(&mut d, open);
            let entries = match window {
                Which::Main => palette::entries(&d.main.state),
                Which::Settings => palette::entries(&d.settings.state),
            };
            let picks: Vec<String> = entries
                .into_iter()
                .filter(|e| !ends.contains(&e.label.as_str()) && !e.label.starts_with("Undo"))
                // The selection's act on the list, never on Settings.
                .filter(|e| !matches!(e.group, Group::Torrents | Group::Files))
                .map(|e| e.label)
                .collect();
            assert!(!picks.is_empty(), "{place}, {window:?}");
            for name in picks {
                for key in [KeyEvent { key: Key::Enter, mods: Mods::default() }, cmd(Key::Enter)] {
                    open_sheet(&mut d, open);
                    let before = kept(&d);
                    search(&mut d, window, &name);
                    let at = listed(&d, window).iter().position(|e| e.label == name);
                    let at = at.unwrap_or_else(|| panic!("{place}, {window:?}: {name} isn't listed"));
                    for _ in 0..at {
                        press(&mut d, Key::Down);
                    }
                    d.key(key);
                    d.settle();
                    d.settle();
                    assert_eq!(kept(&d).0, before.0, "{place}, {window:?}: {name} left the sheet");
                    assert!(kept(&d) == before, "{place}, {window:?}: {name} changed what the sheet holds");
                    // Whatever it opened goes.
                    if d.main.file_dialog().is_some() {
                        d.main.resolve_file_dialog(None).expect("the dialog closes");
                    }
                    if d.settings.file_dialog().is_some() {
                        d.settings.resolve_file_dialog(None).expect("the dialog closes");
                    }
                    d.main.update(|s, _| {
                        s.menu = crate::menu::Menu::Closed;
                        s.zoom.borrow_mut().step(crate::model::zoom::Step::Actual);
                        s.zoom.borrow_mut().step(crate::model::zoom::Step::In);
                        if s.bar.entries().is_empty() {
                            s.bar.tell(Notice::warning("Something happened"));
                        }
                    });
                    close_palette(&mut d);
                }
            }
        }
    }
}
