//! Tab in the main window with Full Keyboard Access off, as macOS has it by default: it reaches
//! each control in the order they're read, the torrent list as one stop, and every stop shows that
//! it has the focus, in every style.

use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::style::theme::Appearance;
use crate::style::{AppStyle, ThemeHalf, begun, find, styles};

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

/// The roles of what a person operates.
const CONTROLS: [&str; 12] =
    ["button", "checkbox", "switch", "radio", "tab", "textbox", "slider", "combobox", "link", "listbox", "grid", "table"];

/// Focusable only to give up the focus it's handed (`Ui::focus_goes_nowhere`, the notices' panel).
const SINKS: [&str; 2] = ["nowhere", "notices-rest"];

fn presses<S: 'static>(rt: &mut Runtime<S>, shift: bool) -> String {
    rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift, ..Mods::default() } });
    settle(rt);
    focus_path(rt).unwrap_or_default()
}

/// One round of Tab and one of ⇧Tab over what `within` holds (the whole window with ""): each
/// enabled control there is a stop, is inside one (a list's rows and their buttons) or is another
/// of a choice's options, the stops go in the order they're read, and ⇧Tab goes back through them.
/// Nothing is listed by hand, so a control added later is caught. The stops, in order.
pub(super) fn whole_round<S: 'static>(rt: &mut Runtime<S>, within: &str) -> Vec<String> {
    let mut stops: Vec<String> = Vec::new();
    // The stops read before the one they follow: the round's end, alone.
    let mut back = Vec::new();
    loop {
        let at = presses(rt, false);
        assert!(!at.is_empty(), "Tab left the focus nowhere after {stops:?}");
        let elements = rt.elements();
        let find = |path: &str| elements.iter().find(|e| !e.exiting && e.path == path).expect("a stop is drawn");
        let now = find(&at);
        assert!(!now.disabled && !now.inert, "{at} is a stop, though it's off");
        if let Some(before) = stops.last() {
            let ([x, y, _, h], [next_x, next_y, _, next_h]) = (find(before).rect, now.rect);
            let below = next_y >= y + h - 1.0;
            let beside = next_y + next_h > y + 1.0 && next_y < y + h - 1.0 && next_x > x;
            if !(below || beside) {
                back.push(format!("{before} → {at}"));
            }
        }
        if stops.first() == Some(&at) {
            break;
        }
        assert!(!stops.contains(&at), "Tab goes round a part only, back to {at}: {stops:#?}");
        stops.push(at);
        assert!(stops.len() < 100, "Tab never comes round: {stops:#?}");
    }
    assert!(back.len() <= 1, "not in reading order: {back:#?}");
    let elements = rt.elements();
    let inside = |path: &str, of: &str| path == of || path.starts_with(&format!("{of}/"));
    let missed: Vec<String> = elements
        .iter()
        .filter(|e| !e.exiting && !e.inert && !e.disabled && e.rect[2] > 0.0 && e.rect[3] > 0.0)
        .filter(|e| e.focusable || CONTROLS.contains(&e.role))
        .filter(|e| !e.key.as_deref().is_some_and(|k| SINKS.contains(&k)))
        .filter(|e| e.path.contains(within))
        .filter(|e| {
            let choice = e.parent.map(|p| &elements[p]).filter(|p| ["radiogroup", "tablist"].contains(&p.role));
            !stops.iter().any(|s| inside(&e.path, s) || inside(s, &e.path) || choice.is_some_and(|c| inside(s, &c.path)))
        })
        .map(|e| format!("{} ({})", e.path, e.role))
        .collect();
    assert!(missed.is_empty(), "Tab never reaches {missed:#?}\nit stops at {stops:#?}");
    let mut reversed = vec![stops[0].clone()];
    reversed.extend(stops[1..].iter().rev().cloned());
    let went: Vec<String> = stops.iter().map(|_| presses(rt, true)).collect();
    reversed.rotate_left(1);
    assert_eq!(went, reversed, "⇧Tab goes back");
    stops
}

/// Every control of the main window and of its popover and dialogs, whichever it has.
#[test]
fn tab_reaches_every_control_of_the_main_window_and_its_dialogs() {
    let mut told = full();
    told.update(|s, _| s.bar.tell(crate::notice::Notice::new("Told again".to_owned())));
    settle(&mut told);
    whole_round(&mut told, "");
    tap(&mut told, "tab-info");
    whole_round(&mut told, "");
    tap(&mut told, "notice-text");
    whole_round(&mut told, "");

    let mut many = keyboard(with_an_album());
    many.update(|s, _| {
        use crate::model::opening::{OpenMany, What};
        s.open_many = Some(OpenMany { what: What::Torrents, items: Vec::new() });
    });
    settle(&mut many);
    whole_round(&mut many, "");

    let one = TorrentInfo { status: Status::Paused, ..torrent(0, "A") };
    let mut clash = keyboard(MemoryService::new().with_torrents(vec![one]).holding("/Films"));
    clash.update(|s, _| crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films")));
    wait(&mut clash, 1.0);
    settle(&mut clash);
    whole_round(&mut clash, "");

    let mut folders = super::folders::open(super::folders::pack(0), (960.0, 540.0));
    folders.set_full_keyboard_access(false);
    folders.set_tab_visits_controls(true);
    settle(&mut folders);
    // Its folder list is picked by the arrows from wherever the focus is, not a stop.
    whole_round(&mut folders, "/buttons/");
}

/// A service that doesn't answer, in every style: Tab reaches Restart service and Space presses it, and VoiceOver reads both
/// what's wrong and the button's name.
#[test]
fn restart_service_is_pressed_by_the_keyboard_in_every_style() {
    for style in styles().iter().chain(begun()).copied() {
        for size in [(960.0, 600.0), (640.0, 320.0)] {
            let service = MemoryService::new();
            let probe = service.probe();
            let mut rt = keyboard(service);
            super::window::resize(&mut rt, size.0, size.1);
            rt.update(move |s, _| {
                for half in [Appearance::Light, Appearance::Dark] {
                    s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
                }
                s.connection = crate::service::Connection::Silent { look_at: std::time::Instant::now(), cant_end: false };
            });
            settle(&mut rt);
            let read = |said: &str| {
                rt.elements().iter().any(|e| !e.exiting && (e.label.as_deref() == Some(said) || e.text.as_deref() == Some(said)))
            };
            for said in ["The Phantom service isn't answering", "Restart service"] {
                assert!(read(said), "{}: {said}", style.id());
            }
            let reached = (0..6).any(|_| presses(&mut rt, false).contains("restart-service"));
            assert!(reached, "{}: Tab never reaches it", style.id());
            rt.key(KeyEvent { key: Key::Text(" ".into()), mods: Mods::default() });
            settle(&mut rt);
            assert_eq!(probe.restarts(), 1, "{}", style.id());
        }
    }
}

/// The window's pixels inside `rect` (points) and a margin for a ring round it.
fn crop((width, height): (u32, u32), bytes: &[u8], [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let px = |v: f32, most: usize| ((v.max(0.0) * 2.0) as usize).min(most);
    let (left, right) = (px(x - 6.0, width), px(x + w + 6.0, width));
    (px(y - 6.0, height)..px(y + h + 6.0, height))
        .flat_map(|row| bytes[(row * width + left) * 4..(row * width + right) * 4].to_vec())
        .collect()
}

fn pixels(rt: &mut Runtime<Phantom>, rect: [f32; 4]) -> Vec<u8> {
    let image = rt.capture_subtree_pixels("app").expect("the window draws on the CPU");
    crop(image.size(), &image.rgba(), rect)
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

/// One round of Tab over a window in which nothing scrolls: each stop draws otherwise with the
/// focus on it than it did with none. The stops' paths.
pub(super) fn each_stop_shows<S: 'static>(rt: &mut Runtime<S>, size: (f32, f32), style: &str) -> Vec<String> {
    rt.update(|_, tx| tx.blur());
    settle(rt);
    let rest = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let mut seen: Vec<String> = Vec::new();
    loop {
        rt.key(KeyEvent { key: Key::Tab, mods: Mods::default() });
        settle(rt);
        let focused = rt.elements().into_iter().find(|e| e.focused && !e.exiting).expect("Tab keeps the focus");
        if seen.contains(&focused.path) {
            return seen;
        }
        let now = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        // A field's frame is round its editor, further out than a button's ring.
        let [x, y, w, h] = focused.rect;
        let out = if focused.role == "textbox" { 12.0 } else { 0.0 };
        let rect = [x - out, y - out, w + 2.0 * out, h + 2.0 * out];
        assert!(y + h <= size.1, "{style}: {} is below the window", focused.path);
        let shown = crop(now.size(), &now.rgba(), rect);
        assert!(shown != crop(rest.size(), &rest.rgba(), rect), "{style}: {} shows no focus", focused.path);
        seen.push(focused.path);
    }
}

/// The dialogs' stops (their × among them) show the focus in every theme.
#[test]
fn every_stop_of_a_dialog_shows_that_it_has_the_focus() {
    for style in std::iter::once(find("phantom").expect("shipped")).chain(begun().iter().copied()) {
        let one = TorrentInfo { status: Status::Paused, ..torrent(0, "A") };
        let mut rt = keyboard(MemoryService::new().with_torrents(vec![one]).holding("/Films"));
        rt.update(move |s, _| {
            for half in [Appearance::Light, Appearance::Dark] {
                s.looks.borrow_mut().set(half, ThemeHalf::defaults(style));
            }
            crate::model::moving::start(s, vec![0], proto::platform::test_path("/Films"));
        });
        wait(&mut rt, 1.0);
        settle(&mut rt);
        let stops = each_stop_shows(&mut rt, (960.0, 540.0), style.id());
        assert!(stops.len() > 4, "{}: {stops:#?}", style.id());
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
