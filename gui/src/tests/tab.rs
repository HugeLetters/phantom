//! Tab in the main window with Full Keyboard Access off, as macOS has it by default: it reaches
//! each control in the order they're read, the torrent list as one stop, and every stop shows that
//! it has the focus, in every style.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::style::theme::Appearance;
use crate::style::{AppStyle, ThemeHalf, begun, styles};

/// The app with Linux's band, which has ☰, and Full Keyboard Access off.
fn keyboard(service: MemoryService) -> Runtime<Phantom> {
    let mut rt = app(service);
    rt.state.frame = Box::new(crate::platform::band::Linux::new());
    rt.set_full_keyboard_access(false);
    rt.set_system_reduced_motion(true);
    settle(&mut rt);
    rt
}

/// The stops, by the key of the focused element or of the nearest keyed one it's in.
const STOPS: [&str; 15] = [
    "main-menu-button",
    "magnet-field",
    "add",
    "add-file",
    "table",
    "tab-files",
    "tab-info",
    "files",
    "copy-magnet",
    "notice",
    "notice-action",
    "notice-dismiss",
    "notice-dismiss-all",
    "show-log",
    "try-again",
];

fn stop(rt: &Runtime<Phantom>) -> String {
    let path = focus_path(rt).unwrap_or_default();
    path.split('/').rev().find(|part| STOPS.contains(part)).map_or(path.clone(), str::to_owned)
}

fn tab(rt: &mut Runtime<Phantom>, shift: bool) -> String {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Mods::default() } });
    settle(rt);
    stop(rt)
}

/// One round of Tab (⇧Tab with `shift`) from the link field, ending on it.
fn round(rt: &mut Runtime<Phantom>, shift: bool) -> Vec<String> {
    tap(rt, "magnet-field");
    let mut stops = Vec::new();
    for _ in 0..30 {
        stops.push(tab(rt, shift));
        if stops.last().is_some_and(|s| s == "magnet-field") {
            break;
        }
    }
    stops
}

/// The album selected, so the details pane shows, with a link typed, so Add is on, and a notice.
fn full() -> Runtime<Phantom> {
    let mut rt = keyboard(with_an_album());
    tap(&mut rt, "rows/1/name");
    tap(&mut rt, "magnet-field");
    rt.paste(MAGNET);
    rt.update(|s, _| s.bar.tell(crate::notice::Notice::new("Told".to_owned())));
    settle(&mut rt);
    rt
}

#[test]
fn tab_reaches_the_main_windows_controls_in_the_order_they_are_read() {
    let mut rt = full();
    let want = ["add", "add-file", "table", "tab-files", "files", "notice", "main-menu-button", "magnet-field"];
    assert_eq!(round(&mut rt, false), want);
    let mut back: Vec<&str> = want[..want.len() - 1].iter().rev().copied().collect();
    back.push("magnet-field");
    assert_eq!(round(&mut rt, true), back, "⇧Tab goes back");
    tap(&mut rt, "tab-info");
    let want = ["add", "add-file", "table", "tab-info", "copy-magnet", "notice", "main-menu-button", "magnet-field"];
    assert_eq!(round(&mut rt, false), want, "the Info tab");
}

#[test]
fn tab_passes_an_add_that_is_off_and_an_empty_list() {
    let mut rt = keyboard(MemoryService::new());
    assert_eq!(round(&mut rt, false), ["add-file", "main-menu-button", "magnet-field"]);
    let mut rt = keyboard(with_an_album());
    assert_eq!(round(&mut rt, false), ["add-file", "table", "main-menu-button", "magnet-field"], "nothing selected, no pane");
}

#[test]
fn tab_reaches_the_buttons_of_the_notices_popover() {
    let mut rt = keyboard(with_an_album());
    rt.update(|s, _| {
        for said in ["One", "Two"] {
            s.bar.tell(crate::notice::Notice::new(said.to_owned()));
        }
    });
    settle(&mut rt);
    tap(&mut rt, "notice-text");
    let reached: Vec<String> = (0..8).map(|_| tab(&mut rt, false)).collect();
    for key in ["notice-dismiss", "notice-dismiss-all"] {
        assert!(reached.iter().any(|r| r == key), "{key}: {reached:?}");
    }
}

/// The window's pixels inside `rect` (points) and a margin for a ring round it.
fn pixels(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let image = rt.capture_subtree_pixels("app").expect("the window draws on the CPU");
    let (width, height) = image.size();
    let (width, height, bytes) = (width as usize, height as usize, image.rgba());
    let px = |v: f32, most: usize| ((v.max(0.0) * 2.0) as usize).min(most);
    let (left, right) = (px(x - 6.0, width), px(x + w + 6.0, width));
    (px(y - 6.0, height)..px(y + h + 6.0, height))
        .flat_map(|row| bytes[(row * width + left) * 4..(row * width + right) * 4].to_vec())
        .collect()
}

/// Each stop draws otherwise with the focus on it than with none, in every style and Appearance.
#[test]
fn every_stop_shows_that_it_has_the_focus() {
    let styles: Vec<&'static dyn AppStyle> = styles().iter().chain(begun()).copied().collect();
    for style in styles.into_iter().filter(|s| ["phantom", "phantom-thieves"].contains(&s.id())) {
        for selected in [false, true] {
            let mut rt = if selected { full() } else { keyboard(with_an_album()) };
            rt.update(move |s, _| {
                for half in [Appearance::Light, Appearance::Dark] {
                    s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
                }
            });
            settle(&mut rt);
            tap(&mut rt, "magnet-field");
            for _ in 0..10 {
                let at = tab(&mut rt, false);
                let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting).expect("Tab keeps the focus");
                let rect = focused.rect;
                let shown = pixels(&mut rt, rect);
                let path = focused.path.clone();
                rt.update(|_, tx| tx.blur());
                settle(&mut rt);
                let at_rest = pixels(&mut rt, rect);
                assert!(shown != at_rest, "{} (selected: {selected}): {at} shows no focus", style.id());
                rt.update(move |_, tx| tx.focus(path.clone(), true));
                settle(&mut rt);
            }
        }
    }
}

/// Space presses the button Tab reached, not what Space does to the selected torrent.
#[test]
fn space_presses_the_button_tab_reached() {
    let mut rt = full();
    let space = KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() };
    let statuses = |rt: &Runtime<Phantom>| rt.state.torrents.iter().map(|t| t.status.clone()).collect::<Vec<_>>();
    let before = statuses(&rt);
    tap(&mut rt, "magnet-field");
    assert_eq!(tab(&mut rt, false), "add");
    rt.key(space.clone());
    settle(&mut rt);
    assert_eq!(rt.state.torrents.len(), before.len() + 1, "Space on Add adds the link");
    assert_eq!(statuses(&rt)[..before.len()], before, "and pauses nothing");
    tap(&mut rt, "magnet-field");
    while tab(&mut rt, false) != "main-menu-button" {}
    rt.key(space);
    settle(&mut rt);
    assert_eq!(rt.state.menu, crate::menu::Menu::Open(crate::menu::Open::Main), "Space on ☰ opens the menu");
}
