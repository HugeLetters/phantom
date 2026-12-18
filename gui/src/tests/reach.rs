//! "Peers can't connect", hard to reach (#9): the status bar's word while peers on the internet likely
//! can't connect, with the cause and what to do on its hover, and Settings ▸ Network's card with the whole.

use proto::HardToReach;

use super::generated::{rect_of, texts_under};
use super::*;
use crate::model::settings::Tab;
use crate::platform::Shown;
use crate::service::Connection;

const WARNING: &str = "Peers can't connect";

/// The texts under the element keyed `key`, in any window's runtime.
fn texts_in<S: 'static>(rt: &Runtime<S>, key: &str) -> Vec<String> {
    let elements = rt.elements();
    let Some(at) = elements.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.path.clone()) else { return Vec::new() };
    elements.into_iter().filter(|e| e.path.starts_with(&at) && !e.exiting).filter_map(|e| e.text).collect()
}

fn rect_in<S: 'static>(rt: &Runtime<S>, key: &str) -> Option<[f32; 4]> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect)
}

fn hard(cause: HardToReach) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(0, "A")]).hard_to_reach(cause));
    wait(&mut rt, 0.5);
    rt
}

fn warned(rt: &Runtime<Phantom>) -> bool {
    super::notices::drawn_text(rt, "reach").as_deref() == Some(WARNING)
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

/// What the hover over the word says, once the pointer rests on it.
fn hover(rt: &mut Runtime<Phantom>) -> Option<String> {
    let at = rect_of(rt, "reach").unwrap();
    rt.pointer_move(at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    wait(rt, 0.1);
    wait(rt, 0.9);
    rt.help_tooltip().map(|(text, _)| text.to_owned())
}

#[test]
fn the_word_takes_the_place_of_connected_while_it_is_hard_to_reach() {
    let mut rt = app(MemoryService::new());
    wait(&mut rt, 0.5);
    assert_eq!(super::notices::drawn_text(&rt, "connection").as_deref(), Some("Connected"), "nothing said while it isn't");
    assert!(!warned(&rt));

    now(&mut rt, Some(HardToReach::NoRouter));
    assert!(warned(&rt));
    assert_eq!(super::notices::drawn_text(&rt, "connection"), None);
    now(&mut rt, None);
    assert!(!warned(&rt), "reachable: the word goes");
    now(&mut rt, Some(HardToReach::NoRouter));
    assert!(warned(&rt));

    let connected = rt.state.connection.clone();
    rt.update(|s, _| s.apply(crate::service::Live::Connection(Connection::Connecting)));
    settle(&mut rt);
    assert!(!warned(&rt), "a service that isn't there says nothing of it");
    rt.update(|s, _| s.apply(crate::service::Live::Connection(connected.clone())));
    settle(&mut rt);
    assert!(!warned(&rt), "nor one just reached, before it does");
}

/// The word is only a word; the cause and what to do are on its hover.
#[test]
fn the_hover_says_the_cause_and_what_to_do() {
    for cause in HardToReach::ALL {
        let mut rt = hard(cause);
        let port = rt.state.service_settings.as_ref().unwrap().listening_on;
        use client::display::reach::{cause as why, fix};
        let tip = hover(&mut rt);
        assert_eq!(tip, Some(format!("{}. {}. More in Settings ▸ Network", why(cause), fix(cause, port))), "{cause:?}");
    }
}

/// At the smallest window and at a zoomed one, with a notice beside the word: nothing is cut.
#[test]
fn the_word_fits_whole_at_every_size() {
    let zoomed = (crate::model::zoom::MAIN_MIN.0 * 2.0, crate::model::zoom::MAIN_MIN.1 * 2.0);
    for cause in HardToReach::ALL {
        for (size, zoom) in [((960.0, 600.0), false), (crate::model::zoom::MAIN_MIN, false), (zoomed, true)] {
            let mut rt = hard(cause);
            rt.set_viewport(size, 2.0);
            if zoom {
                for _ in 0..8 {
                    rt.key(KeyEvent { key: Key::Command('='), mods: Mods { cmd: true, ..Mods::default() } });
                }
            }
            rt.update(|s, _| s.bar.tell(crate::notice::Notice::new("Added the torrent")));
            settle(&mut rt);
            let at = format!("{cause:?} at {size:?}");
            let texts = [texts_under(&rt, "reach"), texts_under(&rt, "notice")].concat();
            assert!(texts.iter().any(|t| t == WARNING) && texts.iter().all(|t| !t.contains('…')), "{at}: {texts:?}");
        }
    }
}

/// Settings ▸ Network says the whole, as the notices do: the title, what it means, the cause, what to
/// do; a button only where Phantom can open the place (System Settings). None while it isn't hard to reach.
#[test]
fn settings_network_says_why_and_what_to_do() {
    for cause in HardToReach::ALL {
        let mut d = desk(MemoryService::new().hard_to_reach(cause));
        d.settle();
        crate::model::settings::open(&mut d.settings.state);
        crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
        d.settle();
        let port = d.settings.state.sheet.as_ref().unwrap().service.as_ref().unwrap().listening_on;
        use client::display::reach::{cause as why, fix, meaning};
        let mut expected = vec![WARNING.to_owned(), meaning().into(), why(cause).into(), fix(cause, port)];
        expected.extend((cause == HardToReach::LocalNetwork).then(|| "Open System Settings".to_owned()));
        assert_eq!(texts_in(&d.settings, "reach-card"), expected, "{cause:?}");
        // The mark doesn't touch the card's edge.
        let (card, mark) = (rect_in(&d.settings, "reach-card").unwrap(), rect_in(&d.settings, "notice-mark").unwrap());
        assert!(mark[0] - card[0] >= 8.0 && mark[1] - card[1] >= 8.0, "{cause:?}: {mark:?} in {card:?}");
    }
    let mut d = desk(MemoryService::new());
    d.settle();
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    assert!(texts_in(&d.settings, "reach-card").is_empty(), "reachable: nothing said");
    // It's told as it changes, while Settings is open.
    d.main.update(|s, _| {
        let (epoch, version) = s.latest;
        let snapshot = proto::Snapshot { epoch, version: version + 1, hard_to_reach: Some(HardToReach::UpnpOff), ..Default::default() };
        s.apply(crate::service::Live::Snapshot(snapshot));
    });
    d.settle();
    assert!(!texts_in(&d.settings, "reach-card").is_empty(), "told while it's open");
}

#[test]
fn open_system_settings_opens_it_at_local_network() {
    let mut d = desk(MemoryService::new().hard_to_reach(HardToReach::LocalNetwork));
    d.settle();
    let shown = Shown::default();
    d.main.state.desktop = Box::new(shown.clone());
    crate::model::settings::open(&mut d.settings.state);
    crate::model::settings::show_tab(&mut d.settings.state, Tab::Network);
    d.settle();
    tap(&mut d.settings, "reach-action");
    d.settle();
    let opened = shown.all();
    assert!(opened.len() == 1 && opened[0].0.to_string_lossy().ends_with("?Privacy_LocalNetwork"), "{opened:?}");
}
