//! Tab in Settings and its sheets with Full Keyboard Access off, as macOS has it by default
//! (`tests::tab::whole_round`).

use super::super::tab::{crop, whole_round};
use super::*;
use crate::style::theme::Appearance;
use crate::style::{ThemeHalf, begun, find};

fn off(mut d: Desk) -> Desk {
    d.settings.set_full_keyboard_access(false);
    d.settings.set_system_reduced_motion(true);
    d.settle();
    d
}

fn page(tab: Tab) -> Desk {
    let mut d = off(appearance_tab_saving(&["System", "Night", "Day"]));
    press(&mut d, &format!("settings-tabs/#0/segment{}", Tab::ALL.iter().position(|t| *t == tab).unwrap()));
    d
}

#[test]
fn tab_reaches_every_control_of_every_page() {
    for tab in Tab::ALL {
        eprintln!("PAGE {tab:?}");
        whole_round(&mut page(tab).settings, "");
    }
}

#[test]
fn tab_reaches_every_control_of_the_sheets_and_questions() {
    for open in ["preset-0-edit", "app-icon-edit", "save-as-open"] {
        eprintln!("SHEET {open}");
        let mut d = page(Tab::Appearance);
        press(&mut d, open);
        d.wait(1.0);
        d.settle();
        whole_round(&mut d.settings, "");
    }
    eprintln!("Sure?");
    let mut d = page(Tab::Appearance);
    press(&mut d, "preset-0-delete");
    whole_round(&mut d.settings, "");
}

/// *Replace?*'s answers are stops, the focus first on Replace.
#[test]
fn tab_reaches_both_answers_of_replace() {
    let mut d = page(Tab::Appearance);
    press(&mut d, "save-as-open");
    type_into(&mut d, "save-as-field", "Night");
    d.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    d.settle();
    tab_to(&mut d, "save-as-cancel");
    tab_to(&mut d, "save-as-replace");
}

/// *Delete* then *Sure?* by the keyboard, and leaving it stops asking.
#[test]
fn delete_asks_and_stops_asking_by_the_keyboard() {
    let mut d = page(Tab::Appearance);
    let saved = |d: &Desk| d.settings.state.saved.list().len();
    let asks = |d: &Desk| d.settings.elements().iter().any(|e| e.label.as_deref() == Some("Press again to delete System"));
    let space = KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };
    tab_to(&mut d, "preset-0-delete");
    d.settings.key(space.clone());
    d.settle();
    assert!(asks(&d), "Sure?");
    d.settings.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
    d.settle();
    assert!(!asks(&d), "leaving it stops asking");
    tab_to(&mut d, "preset-0-delete");
    d.wait(0.6);
    d.settings.key(space.clone());
    d.wait(0.6);
    d.settings.key(space);
    d.wait(1.0);
    d.settle();
    assert_eq!(saved(&d), 2, "Space on Sure? deletes");
}

/// A page taller than the window scrolls to the focused control, clear of the tabs.
#[test]
fn tab_scrolls_the_focused_control_into_view_below_the_tabs() {
    let mut d = page(Tab::Appearance);
    d.settings.set_viewport((600.0, 320.0), 2.0);
    d.settle();
    let tabs = element(&d.settings, "settings-tabs").rect;
    for shift in [false, true] {
        for _ in 0..60 {
            d.settings.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Mods::default() } });
            d.settle();
            let at = d.settings.elements().into_iter().find(|e| e.focused && !e.exiting).expect("a focus");
            if at.path.contains("settings-tabs") {
                continue;
            }
            let [_, y, _, h] = at.rect;
            assert!(y >= tabs[1] + tabs[3] && y + h <= 320.0 && at.visible[3] >= h - 0.5, "{}: {:?} {:?}", at.path, at.rect, at.visible);
        }
    }
}

/// Each stop of the Appearance page draws otherwise with the focus on it than with none, in every
/// theme.
#[test]
fn every_stop_of_the_appearance_page_shows_that_it_has_the_focus() {
    for style in std::iter::once(find("phantom").expect("shipped")).chain(begun().iter().copied()) {
        let mut d = page(Tab::Appearance);
        for half in [Appearance::Light, Appearance::Dark] {
            d.main.state.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
        }
        // Tall enough that nothing scrolls, so each stop is where it was at rest.
        d.settings.set_viewport((600.0, 1100.0), 2.0);
        d.settings.update(|_, tx| tx.blur());
        d.settle();
        let rest = d.settings.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let mut seen: Vec<String> = Vec::new();
        loop {
            d.settings.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
            d.settle();
            let focused = d.settings.elements().into_iter().find(|e| e.focused && !e.exiting).expect("Tab keeps the focus");
            if seen.contains(&focused.path) {
                break;
            }
            let now = d.settings.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            let [x, y, w, h] = focused.rect;
            assert!(y + h <= 1100.0, "{}: {} is below the window", style.id(), focused.path);
            let shown = crop(now.size(), &now.rgba(), [x, y, w, h]);
            assert!(shown != crop(rest.size(), &rest.rgba(), [x, y, w, h]), "{}: {} shows no focus", style.id(), focused.path);
            seen.push(focused.path);
        }
        assert!(seen.len() > 20, "{}: {seen:#?}", style.id());
    }
}
