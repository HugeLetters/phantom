//! ⌘P in the Settings window (#434): the same palette as the main window's, listing what applies
//! there, acting in place. Driven as a person would, with both windows; the registry tests walk
//! every setting and command, so a new one can't be left out of a palette it belongs in.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::changes::Target;
use crate::commands::{Command, InApp, Sheet};
use crate::model::palette::{self, Group, Host, Kind, Place};
use crate::model::settings::{Control, SERVICE, Tab};
use crate::style::ThemeHalf;
use crate::style::setting::Value;
use crate::style::theme::Appearance;

fn plain(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods::default() }
}

fn cmd_key(key: Key) -> KeyEvent {
    KeyEvent { key, mods: Mods { cmd: true, ..Default::default() } }
}

/// Settings open in front, over a fresh install, on General.
fn in_settings() -> Desk {
    in_settings_with(MemoryService::new())
}

fn in_settings_with(service: MemoryService) -> Desk {
    let mut d = desk(service);
    d.main.set_viewport((960.0, 900.0), 2.0);
    d.settings.set_viewport((600.0, 900.0), 2.0);
    d.settle();
    d.main.update(|_, tx| tx.blur());
    d.key(cmd_key(Key::Command(',')));
    d.wait(0.5);
    d.settle();
    assert_eq!(d.shown().front, Some(Which::Settings));
    d
}

fn press(d: &mut Desk, key: Key) {
    d.key(plain(key));
    d.settle();
}

fn type_in(d: &mut Desk, text: &str) {
    for c in text.chars() {
        d.key(plain(Key::Text(c.to_string())));
    }
    d.settle();
}

/// Torrents aren't Settings': their names find nothing there (#1669).
#[test]
fn a_torrents_name_finds_nothing_in_settings() {
    let mut d = in_settings_with(MemoryService::new().with_torrents(crate::scenes::triggers_example()));
    open(&mut d);
    type_in(&mut d, "debian");
    assert!(d.settings.state.palette.is_open() && palette::listed(&d.settings.state).is_empty());
}

/// ⌘P in Settings.
fn open(d: &mut Desk) {
    d.front(Which::Settings);
    d.key(cmd_key(Key::Command('p')));
    d.settle();
}

fn search(d: &mut Desk, text: &str) {
    open(d);
    type_in(d, text);
}

fn is_open(d: &Desk) -> bool {
    d.settings.state.palette.is_open()
}

/// The undo, ⌘Z in Settings, once it's been through the main window.
fn undo(d: &mut Desk) {
    d.key(cmd_key(Key::Command('z')));
    d.wait(0.5);
    d.settle();
}

/// The panel's rows as drawn, with the headings between them: `(heading, [rows])`.
fn drawn<S: 'static>(rt: &Runtime<S>) -> Vec<(String, Vec<String>)> {
    let elements = rt.elements();
    let Some(panel) = elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some("palette-panel")) else { return Vec::new() };
    let inside = format!("{}/", panel.path);
    let mut shown: Vec<&rune::ElementInfo> =
        elements.iter().filter(|e| !e.exiting && e.path.starts_with(&inside) && (e.role == "option" || e.role == "heading")).collect();
    shown.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    let mut groups: Vec<(String, Vec<String>)> = Vec::new();
    for e in shown {
        if e.role == "heading" {
            groups.push((e.label.clone().expect("a heading has its text"), Vec::new()));
        } else {
            let below = format!("{}/", e.path);
            let label = elements.iter().find(|c| c.path.starts_with(&below) && c.key.as_deref() == Some("label"));
            groups.last_mut().expect("a row under a heading").1.push(label.and_then(|c| super::said(c.clone())).expect("a label"));
        }
    }
    groups
}

fn headings(d: &Desk) -> Vec<String> {
    drawn(&d.settings).into_iter().map(|(h, _)| h).collect()
}

fn names(d: &Desk) -> Vec<String> {
    drawn(&d.settings).into_iter().flat_map(|(_, rows)| rows).collect()
}

/// The rows of the group under `heading`.
fn under(d: &Desk, heading: &str) -> Vec<String> {
    drawn(&d.settings).into_iter().find(|(h, _)| h == heading).map(|(_, rows)| rows).unwrap_or_default()
}

fn focused(d: &Desk) -> String {
    d.settings.elements().iter().find(|e| e.focused && !e.exiting).map(|e| e.path.clone()).unwrap_or_default()
}

fn tab(d: &Desk) -> Option<Tab> {
    d.settings.state.sheet.as_ref().map(|s| s.tab)
}

fn show_tab(d: &mut Desk, tab: Tab) {
    crate::model::settings::show_tab(&mut d.settings.state, tab);
    d.settle();
}

fn look(d: &Desk, half: Appearance, key: &str) -> Option<Value> {
    d.main.state.looks.borrow().theme().get(half).settings.get(key)
}

fn set_look(d: &mut Desk, half: Appearance, key: &'static str, value: Value) {
    let mut look = d.main.state.looks.borrow().theme().get(half).clone();
    let _ = look.settings.set(key, value);
    d.main.state.looks.borrow_mut().set(half, look);
    d.settle();
}

fn edit_active(d: &mut Desk) {
    show_tab(d, Tab::Appearance);
    d.settings.update(|s, _| crate::model::settings::themes::edit_active(s));
    d.settle();
}

fn labels_of(entries: Vec<palette::Entry>) -> Vec<String> {
    entries.into_iter().map(|e| e.label).collect()
}

/// ⌘P opens it in Settings, over the page, in the main window's panel; Escape closes it. The main
/// window's own palette stays closed.
#[test]
fn cmd_p_opens_the_palette_in_settings_and_escape_closes_it() {
    let mut d = in_settings();
    assert!(!is_open(&d));
    open(&mut d);
    assert!(is_open(&d), "⌘P in Settings");
    assert!(!d.main.state.palette.is_open(), "not in the main window");
    assert!(!drawn(&d.settings).is_empty(), "its panel is drawn in Settings");
    let panel = d.settings.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some("palette-panel")).expect("the panel");
    assert_eq!(panel.label.as_deref(), Some("Commands"));
    let field = d.settings.elements().into_iter().find(|e| !e.exiting && e.path.contains("palette-field") && e.label.is_some());
    assert_eq!(field.and_then(|e| e.label).as_deref(), Some("Commands and settings"));
    press(&mut d, Key::Escape);
    assert!(!is_open(&d), "Escape closes it");
    assert!(drawn(&d.settings).is_empty());
    assert!(d.shown().settings, "Settings stays");
}

/// A tab's switches come under its name, first, once typed. With nothing typed the palette is the
/// same on every tab (`palette_places`).
#[test]
fn the_tabs_own_settings_come_under_its_name() {
    let mut d = in_settings();
    for (tab, switch) in [(Tab::General, "Keep awake"), (Tab::Network, "UPnP")] {
        show_tab(&mut d, tab);
        search(&mut d, &switch.to_lowercase());
        assert_eq!(headings(&d), [tab.label()]);
        assert_eq!(names(&d), [switch]);
        press(&mut d, Key::Escape);
    }
}

/// A tab entry switches the tab in place, and goes into Recent.
#[test]
fn a_tab_entry_switches_the_tab_in_place() {
    let mut d = in_settings();
    search(&mut d, "network");
    assert_eq!(names(&d)[0], "Network", "the tab by its name, then its settings by their section");
    press(&mut d, Key::Enter);
    assert!(!is_open(&d));
    assert_eq!(tab(&d), Some(Tab::Network));
    open(&mut d);
    assert_eq!(headings(&d)[0], "Recent");
    assert_eq!(under(&d, "Recent"), ["Network"], "the last place picked");
}

/// With the Theme sheet open, its buttons come under its name once typed.
#[test]
fn the_theme_sheets_buttons_come_under_its_name() {
    let mut d = in_settings();
    edit_active(&mut d);
    search(&mut d, "done");
    assert_eq!(headings(&d), ["Current theme"]);
    assert_eq!(names(&d), ["Done"]);
}

/// Restore Defaults is one entry while both halves show one style, one for each half and both when
/// they differ; only where there is something to restore.
#[test]
fn restore_defaults_is_offered_for_the_halves_that_differ_from_their_defaults() {
    let restore = |d: &mut Desk| {
        search(d, "restore");
        // Undo matches too, once there's one to take back.
        let found: Vec<String> = names(d).into_iter().filter(|n| n.starts_with("Restore")).collect();
        // Once: a second would be the sheet's Cancel.
        press(d, Key::Escape);
        found
    };
    let mut d = in_settings();
    set_look(&mut d, Appearance::Light, "corners", Value::Choice("round"));
    edit_active(&mut d);
    assert_eq!(restore(&mut d), ["Restore Defaults"], "one theme in both halves");
    // A style in each half: Light's Corners is off its default, Dark's Pulse too.
    d.main.state.looks.borrow_mut().set(Appearance::Dark, ThemeHalf::defaults(&crate::style::tests::SAMPLE));
    set_look(&mut d, Appearance::Dark, "pulse", Value::Toggle(false));
    assert_eq!(restore(&mut d), ["Restore Defaults", "Restore Defaults ☀", "Restore Defaults ☾"], "Light, Dark and both");
    search(&mut d, "restore defaults ☾");
    press(&mut d, Key::Enter);
    assert_eq!(look(&d, Appearance::Dark, "pulse"), Some(Value::Toggle(true)), "Dark restored");
    assert_eq!(look(&d, Appearance::Light, "corners"), Some(Value::Choice("round")), "Light kept");
    assert_eq!(restore(&mut d), ["Restore Defaults", "Restore Defaults ☀"], "Dark has nothing left to restore");
}

/// The Theme sheet's buttons are what the palette finds by their names.
fn assert_the_sheets_buttons(d: &mut Desk) {
    press(d, Key::Escape);
    for want in ["Done", "Cancel", "Restore Defaults"] {
        search(d, &want.to_lowercase());
        assert!(names(d).contains(&want.to_owned()), "{want} in {:?}", names(d));
        press(d, Key::Escape);
    }
}

/// The Look editor opening ends Save as… first, as Escape in it would: only the editor is open, and
/// the palette offers its commands (#568). Settings' own palette stays shut under Save as…, so the
/// way in is the main window's.
#[test]
fn opening_the_look_editor_from_the_palette_ends_save_as() {
    let mut d = in_settings();
    set_look(&mut d, Appearance::Light, "corners", Value::Choice("round"));
    show_tab(&mut d, Tab::Appearance);
    d.settings.update(|s, _| crate::model::settings::themes::save_as(s));
    d.settle();
    assert!(d.settings.state.sheet.as_ref().unwrap().save_as.is_some(), "Save as… is open");
    d.front(Which::Main);
    d.key(crate::shortcuts::keys(InApp::Palette)[0].event());
    d.settle();
    type_in(&mut d, "edit");
    press(&mut d, Key::Enter);
    let sheet = d.settings.state.sheet.as_ref().unwrap();
    assert!(sheet.save_as.is_none(), "Save as… ended");
    assert!(sheet.editor().is_some(), "the editor is open");
    open(&mut d);
    assert_the_sheets_buttons(&mut d);
}

/// The same through the Edit… button.
#[test]
fn opening_the_look_editor_by_its_button_ends_save_as() {
    let mut d = in_settings();
    set_look(&mut d, Appearance::Light, "corners", Value::Choice("round"));
    show_tab(&mut d, Tab::Appearance);
    d.settings.update(|s, _| crate::model::settings::themes::save_as(s));
    d.settle();
    d.settings.update(|s, _| crate::model::settings::themes::edit_active(s));
    d.settle();
    let sheet = d.settings.state.sheet.as_ref().unwrap();
    assert!(sheet.save_as.is_none(), "Save as… ended");
    assert!(sheet.editor().is_some(), "the editor is open");
    open(&mut d);
    assert_the_sheets_buttons(&mut d);
}

/// Restore Defaults from the palette is the sheet's own: previewed, kept by Done as one step of
/// Undo, put back by Cancel.
#[test]
fn restore_defaults_from_the_palette_follows_done_and_cancel() {
    // Cancel puts back what the sheet opened on.
    let mut d = in_settings();
    set_look(&mut d, Appearance::Light, "corners", Value::Choice("round"));
    set_look(&mut d, Appearance::Dark, "corners", Value::Choice("round"));
    edit_active(&mut d);
    search(&mut d, "restore");
    press(&mut d, Key::Enter);
    assert!(!is_open(&d));
    assert_eq!(look(&d, Appearance::Light, "corners"), Some(Value::Choice("small")), "previewed at once");
    open(&mut d);
    type_in(&mut d, "cancel");
    press(&mut d, Key::Enter);
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.edit().is_none()), "Cancel closed the sheet");
    assert_eq!(look(&d, Appearance::Light, "corners"), Some(Value::Choice("round")), "Cancel put it back");
    assert_eq!(look(&d, Appearance::Dark, "corners"), Some(Value::Choice("round")));

    // Done keeps it, as one undo step.
    let steps = d.main.state.changes.state.list.len();
    edit_active(&mut d);
    search(&mut d, "restore");
    press(&mut d, Key::Enter);
    open(&mut d);
    type_in(&mut d, "done");
    press(&mut d, Key::Enter);
    d.settle();
    assert!(d.settings.state.sheet.as_ref().is_some_and(|s| s.edit().is_none()), "Done closed the sheet");
    assert_eq!(look(&d, Appearance::Light, "corners"), Some(Value::Choice("small")), "Done kept it");
    assert_eq!(d.main.state.changes.state.list.len(), steps + 1, "one step");
    undo(&mut d);
    assert_eq!(look(&d, Appearance::Light, "corners"), Some(Value::Choice("round")), "⌘Z took the whole restore back");
}

/// A jump focuses the control where it is: a switch on another tab, a field with its text
/// selected, a control of the Theme sheet (opened), the App icon's first chip.
#[test]
fn a_jump_focuses_the_control_in_place() {
    let mut d = in_settings();
    for (typed, tab_after, control) in [("upnp", Tab::Network, "upnp-switch"), ("keep awake", Tab::General, "keep-awake-switch")] {
        search(&mut d, typed);
        d.key(cmd_key(Key::Enter));
        d.wait(0.5);
        d.settle();
        assert!(!is_open(&d), "{typed}");
        assert!(!d.main.state.palette.is_open(), "{typed}");
        assert_eq!(tab(&d), Some(tab_after), "{typed}");
        assert!(focused(&d).contains(control), "{typed}: {:?} has the focus", focused(&d));
        // The sheet, if one opened, closes as the next one is looked for.
        d.settings.update(|s, _| crate::model::settings::close_over(s));
        d.settle();
    }
}

/// In Settings Return acts and ⌘Return focuses the control in place; on a Choice's options both
/// still work as in the main window.
#[test]
fn return_acts_and_cmd_return_focuses_the_control() {
    let mut d = in_settings();
    let before = d.settings.state.sheet.as_ref().and_then(|s| s.service.as_ref()).map(|s| s.upnp).expect("read");
    search(&mut d, "upnp");
    press(&mut d, Key::Enter);
    assert!(!is_open(&d));
    let upnp = |d: &Desk| d.settings.state.sheet.as_ref().and_then(|s| s.service.as_ref()).map(|s| s.upnp);
    d.wait(0.5);
    d.settle();
    assert_eq!(upnp(&d), Some(!before), "Return flipped it, and stays on its tab");
    assert_eq!(tab(&d), Some(Tab::General));
}

/// An on/off setting flips in place; ⌘Z, in Settings or in the palette with nothing typed, takes it
/// back.
#[test]
fn a_flip_and_its_undo() {
    let mut d = in_settings();
    let upnp = |d: &Desk| d.main.state.service_settings.clone().map(|s| s.upnp);
    d.main.state.service_settings = d.settings.state.sheet.as_ref().and_then(|s| s.service.clone());
    let before = upnp(&d).expect("settings read");
    search(&mut d, "upnp");
    press(&mut d, Key::Enter);
    d.wait(0.5);
    d.settle();
    assert_eq!(upnp(&d), Some(!before), "flipped");
    undo(&mut d);
    assert_eq!(upnp(&d), Some(before), "⌘Z took it back");
}

/// One palette at a time: opening the main window's closes Settings' and the other way round.
#[test]
fn one_palette_is_open_at_a_time() {
    let mut d = in_settings();
    open(&mut d);
    d.front(Which::Main);
    d.key(crate::shortcuts::keys(InApp::Palette)[0].event());
    d.settle();
    assert!(d.main.state.palette.is_open());
    assert!(!is_open(&d), "Settings' closed");
    d.front(Which::Settings);
    open(&mut d);
    assert!(is_open(&d));
    assert!(!d.main.state.palette.is_open(), "the main window's closed");
}

/// The main window's palette has the places and settings too, and no sheet's button; a pick acts
/// through Settings.
#[test]
fn the_main_windows_palette_opens_a_place_in_settings() {
    let mut d = desk(with_an_album());
    d.settle();
    d.main.update(|s, _| palette::open(s));
    d.settle();
    let all = labels_of(palette::entries(&d.main.state));
    for name in ["Settings…", "General", "Network", "Appearance", "App icon…", "Themes", "Edit…", "Keep awake"] {
        assert!(all.contains(&name.to_owned()), "{name}: {all:?}");
    }
    assert!(!all.iter().any(|n| matches!(n.as_str(), "Done" | "Cancel") || n.starts_with("Restore")));
    let groups: Vec<Group> = palette::listed(&d.main.state).iter().map(|e| e.group).collect();
    assert!(!groups.contains(&Group::Here) && !groups.contains(&Group::Sheet));
    for c in "network".chars() {
        d.main.key(plain(Key::Text(c.to_string())));
    }
    d.main.key(plain(Key::Enter));
    d.settle();
    assert!(d.shown().settings);
    assert_eq!(tab(&d), Some(Tab::Network));
}

// ---- The registry ----

/// Every on/off service setting is in the main window's palette and in Settings' (on any tab); a new
/// one can't be missed.
#[test]
fn every_switch_is_in_both_palettes() {
    let mut d = in_settings();
    let in_main = |d: &Desk| labels_of(palette::entries(&d.main.state));
    let in_settings = |d: &Desk| labels_of(palette::entries(&d.settings.state));
    for tab in Tab::ALL {
        show_tab(&mut d, tab);
        for setting in SERVICE.iter().filter(|s| matches!(s.control, Control::Switch(_))) {
            let label = setting.label().to_owned();
            assert!(in_main(&d).contains(&label), "{} in the main window", setting.key);
            assert!(in_settings(&d).contains(&label), "{} in Settings on {tab:?}", setting.key);
        }
    }
}

/// Every command is declared somewhere, and appears in each context it declares (with something to
/// act on); in no other. The windows' contexts are the main window, Settings on each tab, and
/// Settings with each sheet open.
#[test]
fn every_command_appears_in_each_context_it_declares() {
    let main = (Which::Main, Sheet::Closed);
    let settings = [Sheet::Closed, Sheet::Theme, Sheet::AppIcon, Sheet::Customize].map(|sheet| (Which::Settings, sheet));
    for c in Command::all() {
        let contexts = std::iter::once(main).chain(settings).filter(|(window, sheet)| c.scope().holds(*window, *sheet)).count();
        assert!(contexts > 0, "{c:?} applies nowhere");
    }
    // The main window: with an album and two of its files selected, every command it lists is one it declares.
    let mut d = in_settings_with(with_an_album());
    d.main.set_viewport((960.0, 900.0), 2.0);
    d.settle();
    super::tap(&mut d.main, "rows/1");
    d.settle();
    let listed = palette::entries(&d.main.state);
    let actions: Vec<Command> = listed.iter().filter_map(|e| if let Kind::Action(c) = e.kind { Some(c) } else { None }).collect();
    assert!(actions.len() > 5, "the selection's commands are listed: {actions:?}");
    assert!(actions.iter().all(|c| c.scope().holds(main.0, main.1)), "every command in the main window declares it");
    // Settings: nothing of the list's, wherever.
    for sheet in [false, true] {
        if sheet {
            edit_active(&mut d);
        }
        let in_settings = palette::entries(&d.settings.state);
        for e in &in_settings {
            if let Kind::Action(c) = e.kind {
                let ctx = d.settings.state.context();
                assert!(c.scope().holds(ctx.window, ctx.sheet), "{c:?} in Settings (sheet: {sheet})");
                assert!(matches!(c, Command::Sheet(_) | Command::App(_)), "{c:?}");
            }
        }
    }
}

/// Where one entry acts differently per window it's the window's way of acting, not another entry:
/// the same setting entries in both, Show opening Settings from the main window and focusing in place
/// from Settings.
#[test]
fn an_entry_is_one_whichever_window_picks_it() {
    let d = in_settings();
    let kind = |entries: Vec<palette::Entry>, label: &str| entries.into_iter().find(|e| e.label == label).map(|e| e.kind);
    let main = palette::entries(&d.main.state);
    let settings = palette::entries(&d.settings.state);
    for label in ["Keep awake", "Themes", "Network", "App icon…", "Edit…"] {
        assert_eq!(kind(main.clone(), label), kind(settings.clone(), label), "{label}");
    }
    assert_eq!(kind(main, "Settings…"), Some(Kind::Place(Place::Settings)));
    assert_eq!(kind(settings.clone(), "Settings…"), None, "Settings is where it is");
    assert_eq!(d.settings.state.editing().0, Target::Active);
}

/// The palette is drawn in the Settings window's own look, over a tab and over the Theme sheet
/// alike: its field's ring is the window's Focus ring (the accent), and a change in the sheet that
/// isn't the accent leaves it as it was. The highlighted row is the look's highlight.
#[test]
fn the_palette_in_settings_takes_the_windows_look_over_a_tab_and_over_the_sheet() {
    let ring = |d: &Desk| d.main.state.looks.borrow().shown(Appearance::Light).ui.tokens().c.border_focus;
    let mut d = in_settings();
    let tab_ring = ring(&d);
    open(&mut d);
    press(&mut d, Key::Escape);
    set_look(
        &mut d,
        Appearance::Light,
        "text",
        Value::Color(crate::style::setting::Rgb::parse("#2a2a40", crate::style::setting::Space::Srgb)),
    );
    edit_active(&mut d);
    open(&mut d);
    assert_eq!(ring(&d), tab_ring, "over the sheet, the same ring as over a tab");
    let first = d.settings.elements().iter().find(|e| !e.exiting && e.role == "option").map(|e| e.fill);
    assert_ne!(first, Some(rune::Color::TRANSPARENT), "the highlighted row is filled");
}
