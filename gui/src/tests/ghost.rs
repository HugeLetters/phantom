//! The ghost in Phantom Thieves' status bar (#1012), in the window: a drawing for each state, the words
//! still beside it, and what a change of state does.

use std::time::Instant;

use client::connection::Lost;
use rune::Runtime;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{app, torrent, wait};
use crate::model::Phantom;
use crate::service::{Connection, MemoryService};
use crate::style::thieves::THIEVES;

#[derive(Clone, Copy, Debug)]
enum State {
    Connected,
    Unreachable,
    Connecting,
    Disconnected,
}
use State::*;

const STATES: [State; 4] = [Connected, Unreachable, Connecting, Disconnected];

fn set(s: &mut Phantom, state: State, connected: &Connection) {
    s.unreachable = matches!(state, Unreachable).then_some(proto::HardToReach::NoRouter);
    s.connection = match state {
        Connected | Unreachable => connected.clone(),
        Connecting => Connection::Connecting,
        Disconnected => Connection::Lost { why: Lost::DidNotStart, retry_at: Instant::now() },
    };
}

/// The main window in Phantom Thieves, connected, one paused torrent, and its connection to go back to.
fn window() -> (Runtime<Phantom>, Connection) {
    let paused = proto::TorrentInfo { status: proto::Status::Paused, download_bytes_per_sec: 0, ..torrent(0, "a") };
    let mut rt = app(MemoryService::new().with_torrents(vec![paused]).paused());
    in_style(&mut rt, &THIEVES);
    wait(&mut rt, 1.0);
    let connected = rt.state.connection.clone();
    assert!(matches!(connected, Connection::Connected { .. }), "{connected:?}");
    (rt, connected)
}

fn go(rt: &mut Runtime<Phantom>, state: State, connected: &Connection) {
    rt.update(|s, _| set(s, state, connected));
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

/// The window's pixels where the ghost and the star in its hand are.
fn ghost(rt: &mut Runtime<Phantom>) -> Vec<u8> {
    let [x, y, w, h] = rect(rt, "status-ghost");
    let image = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let (width, scale) = (image.size().0 as usize, 2.0);
    let px = |v: f32| (v * scale) as usize;
    (px(y)..px(y + h)).flat_map(|row| image.rgba()[(row * width + px(x)) * 4..(row * width + px(x + w + 6.0)) * 4].to_vec()).collect()
}

#[test]
fn each_state_has_its_own_ghost_and_the_words_stay_where_they_are() {
    let (mut rt, connected) = window();
    let mut drawn = Vec::new();
    let mut left = Vec::new();
    for state in STATES {
        go(&mut rt, state, &connected);
        wait(&mut rt, 1.5);
        drawn.push((format!("{state:?}"), ghost(&mut rt)));
        left.push(rect(&rt, if matches!(state, Unreachable) { "reach" } else { "connection" })[0]);
    }
    assert!(left.windows(2).all(|w| w[0] == w[1]), "the words move: {left:?}");
    // The bar with nothing where the ghost is.
    let [x, y, w, h] = rect(&rt, "status-ghost");
    let empty = {
        let image = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
        let at = ((y + h) as usize * 2 - 2) * image.size().0 as usize + ((x + w + 5.0) as usize * 2);
        image.rgba()[at * 4..at * 4 + 4].repeat(drawn[0].1.len() / 4)
    };
    drawn.push(("nothing".to_owned(), empty));
    for (i, (name, a)) in drawn.iter().enumerate() {
        for (other, b) in &drawn[i + 1..] {
            let differ = a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count();
            assert!(differ > 100, "{name} and {other} differ by {differ} pixels");
        }
    }
}

/// A change ends in about half a second, and the window then draws no frame; under Reduce Motion it's there at once.
#[test]
fn a_change_of_state_ends_and_under_reduce_motion_is_there_at_once() {
    for reduced in [false, true] {
        let (mut rt, connected) = window();
        rt.set_system_reduced_motion(reduced);
        let mut settled = Vec::new();
        for state in STATES {
            go(&mut rt, state, &connected);
            wait(&mut rt, 1.5);
            settled.push(ghost(&mut rt));
        }
        go(&mut rt, Connected, &connected);
        wait(&mut rt, 1.5);
        let mut window = Asleep::new(rt, 1.0, |s| &s.screen.locals);
        for (i, state) in STATES.into_iter().enumerate().skip(1).chain([(0, Connected)]) {
            go(&mut window.rt, state, &connected);
            window.handle();
            if reduced {
                assert!(ghost(&mut window.rt) == settled[i], "{state:?} is there at once");
            } else {
                window.pass(0.1);
                assert!(ghost(&mut window.rt) != settled[i], "{state:?} is on its way");
                window.pass(0.9);
                assert!(ghost(&mut window.rt) == settled[i], "{state:?} has arrived");
            }
            window.pass(2.0);
            assert_eq!(window.pass(1.0), 0, "{state:?}: asleep again");
        }
    }
}

/// The ghost takes more of the bar than Phantom's dot, and the totals still give way to a notice's line: at no
/// width do both show with the line cut.
#[test]
fn a_notices_line_is_whole_beside_the_ghost_and_the_totals() {
    let (mut rt, connected) = window();
    go(&mut rt, Unreachable, &connected);
    rt.update(|s, _| {
        s.torrents[0].download_bytes_per_sec = 88 << 20;
        for _ in 0..2 {
            s.bar.tell(crate::notice::Notice::error("Not a magnet link or .torrent URL"));
        }
    });
    let at = |rt: &mut Runtime<Phantom>, width: u16| {
        rt.set_viewport((f32::from(width), 320.0), 1.0);
        for _ in 0..30 {
            rt.frame(super::FRAME);
        }
        let totals = rt.elements().into_iter().any(|e| e.key.as_deref() == Some("totals") && e.rect[2] > 0.0);
        (rect(rt, "notice-text")[2], totals)
    };
    let (whole, totals) = at(&mut rt, 1400);
    assert!(totals, "there's room for both");
    for width in (640..900).step_by(4) {
        let (line, totals) = at(&mut rt, width);
        assert!(!totals || line > whole - 0.5, "{width}: the totals show and the line is {line} of {whole}");
    }
}
