//! "Peers can't connect", hard to reach (#9): the status bar's warning while peers on the internet likely can't connect,
//! and the popover a click opens with the likely cause and what to do.

use proto::HardToReach;

use super::generated::{rect_of, texts_under};
use super::notices::{drawn_text, focused};
use super::*;
use crate::model::settings::Tab;
use crate::model::zoom::MAIN_MIN;
use crate::platform::Shown;
use crate::service::Connection;

const WARNING: &str = "Peers can't connect";

fn hard(cause: HardToReach) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]).hard_to_reach(cause));
    wait(&mut rt, 0.5);
    rt
}

fn warned(rt: &Runtime<Phantom>) -> bool {
    texts_under(rt, "reach-trigger").iter().any(|t| t == WARNING)
}

/// What the popover says, while it's open.
fn popover(rt: &Runtime<Phantom>) -> Vec<String> {
    texts_under(rt, "reach-panel")
}

/// What the service says of it next.
fn now(rt: &mut Runtime<Phantom>, cause: Option<HardToReach>) {
    let (epoch, version) = rt.state.latest;
    let torrents = rt.state.torrents.clone();
    let watching = rt.state.pane.watching.clone();
    let snapshot = proto::Snapshot { epoch, version: version + 1, torrents, watching, hard_to_reach: cause, ..Default::default() };
    rt.update(move |s, _| s.apply(crate::service::Live::Snapshot(snapshot)));
    settle(rt);
}

fn press(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

#[test]
fn the_warning_takes_the_place_of_connected_while_it_is_hard_to_reach() {
    let mut rt = app(MemoryService::new());
    wait(&mut rt, 0.5);
    assert_eq!(drawn_text(&rt, "connection").as_deref(), Some("Connected"), "nothing said while it isn't");
    assert!(!warned(&rt));

    now(&mut rt, Some(HardToReach::NoRouter));
    assert!(warned(&rt));
    assert_eq!(drawn_text(&rt, "connection"), None);
    let at = rect_of(&rt, "reach-trigger").unwrap();
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(&mut rt, 0.1);
    wait(&mut rt, 0.9);
    assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some("Your router didn't answer Phantom's UPnP request"), "its hover says why");

    tap(&mut rt, "reach-trigger");
    assert!(!popover(&rt).is_empty());
    now(&mut rt, None);
    assert!(!warned(&rt) && popover(&rt).is_empty(), "reachable: the warning goes, and the popover with it");
    now(&mut rt, Some(HardToReach::NoRouter));
    assert!(warned(&rt) && popover(&rt).is_empty(), "hard to reach again: it doesn't open by itself");

    let connected = rt.state.connection.clone();
    rt.update(|s, _| s.apply(crate::service::Live::Connection(Connection::Connecting)));
    settle(&mut rt);
    assert!(!warned(&rt), "a service that isn't there says nothing of it");
    rt.update(|s, _| s.apply(crate::service::Live::Connection(connected.clone())));
    settle(&mut rt);
    assert!(!warned(&rt), "nor one just reached, before it does");
}

#[test]
fn the_popover_says_the_cause_and_what_to_do() {
    for cause in HardToReach::ALL {
        let mut rt = hard(cause);
        assert!(popover(&rt).is_empty(), "closed until it's clicked");
        tap(&mut rt, "reach-trigger");
        let port = rt.state.service_settings.as_ref().unwrap().listening_on;
        let said = popover(&rt);
        use client::display::reach::{cause as why, fix, meaning};
        let mut expected = vec![WARNING.to_owned(), meaning().into(), why(cause).into(), fix(cause, port)];
        expected.extend(match cause {
            HardToReach::LocalNetwork => Some("Open System Settings".to_owned()),
            HardToReach::UpnpOff | HardToReach::Refused => Some("Open settings".to_owned()),
            HardToReach::NoRouter | HardToReach::NoPublicAddress => None,
        });
        assert_eq!(said, expected, "{cause:?}");
    }
}

/// At the smallest window and at a zoomed one, with a notice beside the warning: the popover is
/// inside the window, above the bar, and nothing in either is cut.
#[test]
fn the_warning_and_its_popover_fit_whole_at_every_size() {
    let zoomed = (MAIN_MIN.0 * 2.0, MAIN_MIN.1 * 2.0);
    for cause in HardToReach::ALL {
        for (size, zoom) in [((960.0, 600.0), false), (MAIN_MIN, false), (zoomed, true)] {
            let mut rt = hard(cause);
            rt.set_viewport(size, 2.0);
            if zoom {
                for _ in 0..8 {
                    rt.key(KeyEvent { key: Key::Command('='), mods: Mods { cmd: true, ..Mods::default() } });
                }
            }
            rt.update(|s, _| s.bar.tell(crate::notice::Notice::new("Added the torrent")));
            settle(&mut rt);
            tap(&mut rt, "reach-trigger");
            // Twice: the room above the bar is measured from the frame before.
            settle(&mut rt);
            settle(&mut rt);
            let at = format!("{cause:?} at {size:?}");
            let texts = [popover(&rt), texts_under(&rt, "reach-trigger"), texts_under(&rt, "notice")].concat();
            assert!(texts.iter().any(|t| t == WARNING) && texts.iter().all(|t| !t.contains('…')), "{at}: {texts:?}");
            let window = rect_of(&rt, "app").unwrap();
            let (panel, bar) = (rect_of(&rt, "reach-panel").unwrap(), rect_of(&rt, "totals").unwrap());
            assert!(panel[0] >= 0.0 && panel[1] >= 0.0 && panel[0] + panel[2] <= window[2], "{at}: {panel:?} in {window:?}");
            assert!(panel[1] + panel[3] <= bar[1] + 0.5, "{at}: {panel:?} above {bar:?}");
            let inner = rt.elements().into_iter().filter(|e| e.path.contains("reach-panel") && e.text.is_some());
            for text in inner {
                assert!(text.rect[1] + text.rect[3] <= panel[1] + panel[3], "{at}: {:?} in {panel:?}", text.text);
            }
        }
    }
}

/// From the keyboard: Tab reaches the warning, Space opens the popover and the focus goes in it, Escape
/// closes it first (the selection stays) and the focus goes back.
#[test]
fn the_keyboard_opens_and_closes_the_popover() {
    // One with a button, one with no control at all.
    for cause in [HardToReach::UpnpOff, HardToReach::NoRouter] {
        opens_and_closes_from_the_keyboard(cause);
    }
}

fn opens_and_closes_from_the_keyboard(cause: HardToReach) {
    let mut rt = hard(cause);
    tap(&mut rt, "rows/0");
    let mut tabs = 0;
    while !focused(&rt).is_some_and(|f| f.contains("reach-trigger")) {
        press(&mut rt, Key::Tab);
        tabs += 1;
        assert!(tabs < 60, "Tab reaches the warning");
    }
    press(&mut rt, Key::Text(" ".into()));
    assert!(!popover(&rt).is_empty(), "Space opens it");
    assert!(focused(&rt).is_some_and(|f| f.contains("reach-panel")), "the focus is in it: {:?}", focused(&rt));
    press(&mut rt, Key::Escape);
    assert!(popover(&rt).is_empty(), "Escape closes it");
    assert_eq!(rt.state.table.selected_len(), 1, "and nothing else");
    assert!(focused(&rt).is_some_and(|f| f.contains("reach-trigger")), "the focus is back: {:?}", focused(&rt));
    press(&mut rt, Key::Escape);
    assert_eq!(rt.state.table.selected_len(), 0, "the next Escape is the page's");
}

#[test]
fn open_system_settings_opens_it_at_local_network() {
    let mut rt = hard(HardToReach::LocalNetwork);
    let shown = Shown::default();
    rt.state.desktop = Box::new(shown.clone());
    tap(&mut rt, "reach-trigger");
    tap(&mut rt, "reach-action");
    let opened = shown.all();
    assert!(opened.len() == 1 && opened[0].0.to_string_lossy().ends_with("?Privacy_LocalNetwork"), "{opened:?}");
    assert!(popover(&rt).is_empty(), "the popover closes");
}

#[test]
fn open_settings_opens_settings_at_what_to_change() {
    for (cause, key) in [(HardToReach::UpnpOff, "upnp"), (HardToReach::Refused, "listen_port")] {
        let mut d = desk(MemoryService::new().hard_to_reach(cause));
        d.settle();
        tap(&mut d.main, "reach-trigger");
        tap(&mut d.main, "reach-action");
        d.settle();
        let sheet = d.settings.state.sheet.as_ref().expect("Settings opens");
        assert_eq!(sheet.tab, Tab::Network);
        assert!(d.shown().settings, "in front");
        assert_eq!(sheet.focus, Some(key), "{cause:?}: the focus goes to its control");
        assert!(popover(&d.main).is_empty(), "the popover closes");
    }
}
