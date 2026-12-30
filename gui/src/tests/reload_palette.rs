//! The command palette in Persona 3 Reload's two styles (#12): the wipe it comes and goes by, and that it never holds
//! anything up.

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::progress::in_style;
use super::reload_notices::window;
use super::{FRAME, app, settle, torrent, wait};
use crate::commands::InApp;
use crate::model::Phantom;
use crate::service::MemoryService;
use crate::style::reload::BOTH;

fn key(rt: &mut Runtime<Phantom>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
}

fn cmd_p(rt: &mut Runtime<Phantom>) {
    rt.key(crate::shortcuts::keys(InApp::Palette)[0].event());
}

fn frames(rt: &mut Runtime<Phantom>, n: usize) {
    (0..n).for_each(|_| _ = rt.frame(FRAME));
}

fn type_at_once(rt: &mut Runtime<Phantom>, text: &str) {
    for c in text.chars() {
        key(rt, Key::Text(c.to_string()));
    }
}

/// The palette that's open, not one leaving: where it is.
fn panel(rt: &Runtime<Phantom>) -> Option<[f32; 4]> {
    let open = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("palette-panel") && !e.inert && !e.exiting);
    open.map(|e| e.rect)
}

fn drawn(rt: &Runtime<Phantom>) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some("palette-panel"))
}

/// The points of `rect` as they're painted, a row after another; `scale` 2.
fn painted(rt: &mut Runtime<Phantom>, [x, y, w, h]: [f32; 4]) -> Vec<[u8; 4]> {
    let picture = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let (wide, rgba) = (picture.size().0 as usize, picture.rgba());
    let [x, y, w, h] = [x, y, w, h].map(|v| (v * 2.0) as usize);
    let at = |px: usize, py: usize| <[u8; 4]>::try_from(&rgba[(py * wide + px) * 4..][..4]).expect("a point");
    (y..y + h).flat_map(|py| (x..x + w).map(move |px| at(px, py))).collect()
}

/// How many points differ by more than the edges of letters do as they round.
fn differ(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
    a.iter().zip(b).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8)).count()
}

fn rest(rt: &mut Runtime<Phantom>) {
    wait(rt, 1.0);
}

/// The window's box of the palette at rest and without it, and how many points that is.
fn open_and_shut(rt: &mut Runtime<Phantom>) -> ([f32; 4], Vec<[u8; 4]>, Vec<[u8; 4]>) {
    cmd_p(rt);
    rest(rt);
    let rect = panel(rt).expect("open");
    let open = painted(rt, rect);
    key(rt, Key::Escape);
    rest(rt);
    assert!(!drawn(rt));
    (rect, open, painted(rt, rect))
}

#[test]
fn the_palette_takes_letters_arrows_and_return_from_its_first_frame() {
    for style in BOTH {
        let mut rt = window(style);
        cmd_p(&mut rt);
        rt.frame(FRAME);
        assert!(panel(&rt).is_some(), "{style}: it takes the pointer");
        type_at_once(&mut rt, "zoom");
        rt.frame(FRAME);
        assert_eq!(rt.state.palette.query.text, "zoom", "{style}");
        rt.frame(FRAME);
        key(&mut rt, Key::Down);
        key(&mut rt, Key::Enter);
        frames(&mut rt, 1);
        assert!(!rt.state.palette.is_open(), "{style}");
        assert!(rt.state.zoom.borrow().get().percent() < 100, "{style}: the second row, Zoom Out, ran");
    }
}

#[test]
fn what_is_behind_takes_clicks_and_keys_as_the_palette_closes() {
    for style in BOTH {
        let mut rt = app(MemoryService::new().with_torrents(vec![torrent(1, "A"), torrent(2, "B")]));
        in_style(&mut rt, style);
        settle(&mut rt);
        let (x, y) = rt.find("2/name").expect("the second row");
        cmd_p(&mut rt);
        rest(&mut rt);
        key(&mut rt, Key::Escape);
        rt.frame(FRAME);
        assert!(drawn(&rt) && panel(&rt).is_none(), "{style}: it's still to be seen");
        // Under where the palette is.
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(FRAME);
        assert_eq!(rt.state.table.selected().collect::<Vec<_>>(), ["2"], "{style}");
        key(&mut rt, Key::Up);
        rt.frame(FRAME);
        assert_eq!(rt.state.table.selected().collect::<Vec<_>>(), ["1"], "{style}");
        assert!(drawn(&rt), "{style}: all while it was leaving");
    }
}

/// The edge uncovers it over a few frames, some of it already in the first; the circles eat it away in as many.
#[test]
fn the_palette_is_uncovered_and_eaten_away_within_fifteen_hundredths_of_a_second() {
    for style in BOTH {
        let mut rt = window(style);
        let (rect, open, shut) = open_and_shut(&mut rt);
        let all = differ(&open, &shut);
        cmd_p(&mut rt);
        rt.frame(FRAME);
        let first = differ(&painted(&mut rt, rect), &open);
        assert!(first > all / 4 && first < all * 9 / 10, "{style}: partly there at once: {first} of {all} to go");
        frames(&mut rt, 8);
        assert!(differ(&painted(&mut rt, rect), &open) < all / 100, "{style}: whole in 0.15 s");

        key(&mut rt, Key::Escape);
        rt.frame(FRAME);
        frames(&mut rt, 4);
        let midway = painted(&mut rt, rect);
        assert!(differ(&midway, &open) > all / 4 && differ(&midway, &shut) > all / 10, "{style}: partly gone");
        frames(&mut rt, 4);
        for frame in 9..20 {
            rt.frame(FRAME);
            let still = differ(&painted(&mut rt, rect), &shut);
            assert!(still < all / 100, "{style}: gone 0.15 s after it began to go, frame {frame}: {still}");
        }
    }
}

#[test]
fn opened_again_as_it_closes_the_palette_goes_back_from_where_it_is() {
    for style in BOTH {
        let mut rt = window(style);
        let (rect, open, _) = open_and_shut(&mut rt);
        cmd_p(&mut rt);
        rest(&mut rt);
        key(&mut rt, Key::Escape);
        frames(&mut rt, 5);
        let left = differ(&painted(&mut rt, rect), &open);
        cmd_p(&mut rt);
        frames(&mut rt, 4);
        let back = differ(&painted(&mut rt, rect), &open);
        assert!(back < left, "{style}: {left} then {back}");
        type_at_once(&mut rt, "z");
        rt.frame(FRAME);
        assert_eq!(rt.state.palette.query.text, "z", "{style}: it takes the keys at once");
        key(&mut rt, Key::Backspace);
        rest(&mut rt);
        assert!(differ(&painted(&mut rt, rect), &open) < open.len() / 100, "{style}: whole again");
    }
}

/// Filtered as it opens, the box gets lower; the edge goes on over it where it would have been.
#[test]
fn the_edge_does_not_jump_as_the_list_is_filtered_while_the_palette_opens() {
    for style in BOTH {
        let [mut whole, mut filtered] = [window(style), window(style)];
        let rect = open_and_shut(&mut whole).0;
        open_and_shut(&mut filtered);
        // The right end of the search row, clear of what's typed and of what the field says while nothing is.
        let right = [rect[0] + rect[2] * 0.6, rect[1], rect[2] * 0.4, 30.0];
        for rt in [&mut whole, &mut filtered] {
            cmd_p(rt);
            rt.frame(FRAME);
        }
        type_at_once(&mut filtered, "zoom");
        for frame in 0..6 {
            for rt in [&mut whole, &mut filtered] {
                rt.frame(FRAME);
            }
            let (a, b) = (painted(&mut whole, right), painted(&mut filtered, right));
            assert!(differ(&a, &b) < 40, "{style}, frame {frame}: {}", differ(&a, &b));
        }
        assert!(panel(&filtered).expect("open")[3] < rect[3] - 100.0, "{style}: it did get lower");
    }
}

#[test]
fn in_the_smallest_window_the_palette_fits_and_opens_and_closes() {
    for style in BOTH {
        let mut rt = rune::App::new(crate::spec()).headless_runtime((640.0, 320.0), Env { system_dark: true, scale: 2.0 });
        rt.state = Phantom::new(Box::new(MemoryService::new().with_torrents(vec![torrent(1, "A")])));
        in_style(&mut rt, style);
        settle(&mut rt);
        rt.state.screen.locals.hold_turning(true);
        let (rect, open, shut) = open_and_shut(&mut rt);
        assert!(rect[1] + rect[3] <= 320.0, "{style}: {rect:?}");
        cmd_p(&mut rt);
        frames(&mut rt, 10);
        assert_eq!(panel(&rt), Some(rect), "{style}");
        assert!(differ(&painted(&mut rt, rect), &open) < open.len() / 100, "{style}");
        key(&mut rt, Key::Escape);
        frames(&mut rt, 11);
        assert!(differ(&painted(&mut rt, rect), &shut) < open.len() / 100, "{style}");
    }
}

#[test]
fn under_reduce_motion_the_palette_is_there_and_gone_at_once() {
    for style in BOTH {
        let mut rt = window(style);
        rt.set_system_reduced_motion(true);
        frames(&mut rt, 3);
        let (rect, open, shut) = open_and_shut(&mut rt);
        cmd_p(&mut rt);
        rt.frame(FRAME);
        assert!(differ(&painted(&mut rt, rect), &open) < open.len() / 100, "{style}");
        key(&mut rt, Key::Escape);
        rt.frame(FRAME);
        assert!(!drawn(&rt), "{style}: nothing leaves");
        assert!(differ(&painted(&mut rt, rect), &shut) < open.len() / 100, "{style}");
    }
}
