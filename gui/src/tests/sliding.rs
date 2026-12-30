//! A list's mark sliding from row to row (#1781), in Persona 3 Reload's two styles.
use proto::{Status, TorrentFailure, TorrentInfo};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::progress::in_style;
use super::{FRAME, app, tap, torrent, wait};
use crate::model::Phantom;
use crate::model::layout::Column;
use crate::service::MemoryService;
use crate::style::reload::{BOTH, FULL_MOON, Reload};

/// `n` torrents, the fourth failed, none reporting anything, row 2 selected.
fn list(style: &'static Reload, n: u64) -> Runtime<Phantom> {
    let torrents = (0..n).map(|i| {
        let status = if i == 3 { Status::Error { failure: TorrentFailure::DiskFull } } else { Status::Paused };
        TorrentInfo { status, download_bytes_per_sec: 0, ..torrent(i, &format!("Torrent {i:03}")) }
    });
    let mut rt = app(MemoryService::new().with_torrents(torrents.collect()).paused());
    in_style(&mut rt, style);
    rt.set_viewport((960.0, 600.0), 2.0);
    wait(&mut rt, 1.0);
    tap(&mut rt, "rows/2");
    rt.pointer_leave();
    rt.state.screen.locals.hold_turning(true);
    wait(&mut rt, 2.0);
    rt
}

fn press(rt: &mut Runtime<Phantom>, key: Key, shift: bool) {
    rt.key(KeyEvent { key, mods: Mods { shift, ..Default::default() } });
}

fn pixels(rt: &mut Runtime<Phantom>, key: &str) -> Vec<u8> {
    rt.capture_subtree_pixels(key).unwrap_or_else(|_| panic!("{key} isn't drawn")).rgba().to_vec()
}

/// The lines of a row's picture, but its ends: at the left the toggle and the keyboard's slanted piece, at the right the
/// bar's round end.
fn lines(picture: &[u8]) -> Vec<&[u8]> {
    // Two pixels a point.
    let tall = (FULL_MOON_ROW * 2.0) as usize;
    picture.chunks(picture.len() / tall).map(|line| &line[4 * 120..line.len() - 4 * 60]).collect()
}

const FULL_MOON_ROW: f32 = 30.0;

/// The same to the eye: each color as much as it's opaque.
fn near(a: &[u8], b: &[u8]) -> bool {
    let shown = |p: &[u8]| [0, 1, 2, 3].map(|i| if i == 3 { p[3] } else { (u16::from(p[i]) * u16::from(p[3]) / 255) as u8 });
    a.chunks(4).zip(b.chunks(4)).all(|(a, b)| shown(a).iter().zip(shown(b)).all(|(a, b)| a.abs_diff(b) <= 2))
}

/// Each of `midway`'s lines under the row's room at its top: `on` the bar, as `chosen`, or `off` it, as `plain`.
fn split(midway: &[u8], chosen: &[u8], plain: &[u8]) -> String {
    let (m, c, p) = (lines(midway), lines(chosen), lines(plain));
    assert!(!near(c.concat().as_slice(), p.concat().as_slice()), "the two differ");
    (8..m.len())
        .map(|y| match (near(m[y], c[y]), near(m[y], p[y])) {
            (true, false) => 'c',
            (false, true) => 'p',
            (true, true) => '=',
            (false, false) => 'x',
        })
        .collect()
}

/// As the bar comes down into a row, what's above its foot is as the row is chosen and what's under as it was, to the
/// pixel: words, an error's red, the progress bar and all.
fn assert_split(split: &str) {
    let last_on = split.rfind('c').expect("some is on the bar");
    let first_off = split.find('p').expect("some isn't yet");
    assert!(split.matches('c').count() >= 4 && split.matches('p').count() >= 4, "{split}");
    assert!(split.matches('x').count() <= 3, "{split}");
    assert!(split[..first_off].rfind('c').is_some() && split[first_off..last_on.max(first_off)].matches('c').count() == 0, "{split}");
}

/// The row the bar comes to is selected as the key lands: under the bar's foot it's as a selected row without the keys.
#[test]
fn midway_a_row_has_the_colors_of_both_sides_of_the_bars_edge() {
    for style in BOTH {
        for shift in [false, true] {
            let mut rt = list(style, 8);
            let step = |rt: &mut Runtime<Phantom>, key, shift| {
                press(rt, key, shift);
                wait(rt, 2.0);
            };
            step(&mut rt, Key::Down, true);
            step(&mut rt, Key::Down, true);
            // Selected, the keys on the next row.
            let plain = pixels(&mut rt, "3");
            step(&mut rt, Key::Up, true);
            let chosen = pixels(&mut rt, "3");
            step(&mut rt, Key::Up, shift);
            if !shift {
                step(&mut rt, Key::Down, false);
                step(&mut rt, Key::Up, false);
            }
            press(&mut rt, Key::Down, shift);
            rt.frame(FRAME);
            rt.frame(FRAME);
            assert_split(&split(&pixels(&mut rt, "3"), &chosen, &plain));
        }
    }
}

/// With Reduce Motion the bar is there in the key's own frame, and the list is then what it is once it has slid.
#[test]
fn under_reduce_motion_the_bar_is_there_at_once_and_as_it_lands() {
    let mut still = list(&FULL_MOON, 8);
    still.set_system_reduced_motion(true);
    wait(&mut still, 2.0);
    press(&mut still, Key::Down, false);
    still.frame(FRAME);
    let at_once = pixels(&mut still, "table");
    for _ in 0..30 {
        still.frame(FRAME);
    }
    assert!(pixels(&mut still, "table") == at_once);

    let mut rt = list(&FULL_MOON, 8);
    press(&mut rt, Key::Down, false);
    wait(&mut rt, 2.0);
    assert!(pixels(&mut rt, "table") == at_once);
}

/// No view is built for a frame of the slide: the key's, and one as the bar lands.
#[test]
fn nothing_is_built_while_the_bar_moves() {
    let mut rt = list(&FULL_MOON, 8);
    press(&mut rt, Key::Down, false);
    rt.frame(FRAME);
    rt.frame(FRAME);
    let mut at = vec![];
    for f in 0..90 {
        let before = rt.state.screen.locals.views();
        rt.frame(FRAME);
        at.extend((rt.state.screen.locals.views() > before).then_some(f));
    }
    assert!(at.len() == 1 && at[0] > 5, "views built in frames {at:?}");
}

/// A held key leaves the bar no further than two rows behind, and it lands on the last.
#[test]
fn a_held_key_keeps_the_bar_close() {
    let mut rt = list(&FULL_MOON, 40);
    // Tall enough that the list doesn't scroll: rows are captured where they were.
    rt.set_viewport((960.0, 1200.0), 2.0);
    wait(&mut rt, 1.0);
    let rest = |rt: &mut Runtime<Phantom>, row: u64| pixels(rt, &row.to_string());
    let plain: Vec<_> = (0..12).map(|i| rest(&mut rt, i)).collect();
    for step in 1..9 {
        press(&mut rt, Key::Down, false);
        rt.frame(FRAME);
        rt.frame(FRAME);
        // The cursor is on row 2 + step: nothing three rows above it has a part of the bar.
        let far = step - 1;
        // Rows from 3 on: the first three had the bar or are over it.
        if far > 2 {
            let now = rest(&mut rt, far);
            assert!(near(&now, &plain[far as usize]), "step {step}: the bar is over row {far}");
        }
    }
    wait(&mut rt, 2.0);
    assert!(!near(&rest(&mut rt, 10), &plain[10]));
}

/// From further than two rows away the bar sets off two from its new row; to a row that isn't built yet it's there.
#[test]
fn from_far_the_bar_sets_off_two_rows_away() {
    let mut rt = list(&FULL_MOON, 40);
    let plain: Vec<_> = (0..12).map(|i| pixels(&mut rt, &i.to_string())).collect();
    for _ in 0..6 {
        press(&mut rt, Key::Down, false);
    }
    for _ in 0..3 {
        rt.frame(FRAME);
    }
    for row in [3, 4] {
        assert!(near(&pixels(&mut rt, &row.to_string()), &plain[row]), "row {row} is passed over");
    }
    assert!(!near(&pixels(&mut rt, "7"), &plain[7]), "the bar comes from two rows above");
    wait(&mut rt, 2.0);

    press(&mut rt, Key::End, false);
    rt.frame(FRAME);
    rt.frame(FRAME);
    assert!(rt.elements().iter().all(|e| e.exiting || !e.path.contains("on-the-mark")), "a row not built before has the bar at once");
}

/// How far below the row keyed `row` the window on it is: how far the bar has yet to go, in points.
fn behind(rt: &Runtime<Phantom>, row: &str) -> f32 {
    let elements = rt.elements();
    let of = |end: String| elements.iter().find(|e| !e.exiting && e.path.ends_with(&end)).unwrap_or_else(|| panic!("{end}")).rect[1];
    of(format!("rows/{row}/on-the-mark")) - of(format!("rows/{row}"))
}

/// Sorted with the bar midway, it goes with its row.
#[test]
fn sorted_midway_the_bar_goes_with_its_row() {
    let way = |sort: bool| {
        let mut rt = list(&FULL_MOON, 8);
        crate::model::sort_by(&mut rt.state, Column::Name);
        wait(&mut rt, 2.0);
        press(&mut rt, Key::Down, false);
        rt.frame(FRAME);
        rt.frame(FRAME);
        let to = rt.state.table.cursor().expect("a cursor").to_owned();
        if sort {
            rt.update(|s, _| crate::model::sort_by(s, Column::Name));
        }
        (0..4)
            .map(|_| {
                rt.frame(FRAME);
                behind(&rt, &to)
            })
            .collect::<Vec<_>>()
    };
    let (sorted, unsorted) = (way(true), way(false));
    eprintln!("sorted {sorted:?} unsorted {unsorted:?}");
    assert!(sorted.iter().zip(&unsorted).all(|(a, b)| (a - b).abs() < 0.75), "{sorted:?} {unsorted:?}");
}

/// The second copy of a row's content takes no press or focus, and a screen reader hears each thing once: a click and
/// a double-click midway act as they do at rest.
#[test]
fn the_second_copy_is_neither_heard_nor_pressed() {
    let mut rt = list(&FULL_MOON, 8);
    // How often the tree says each torrent's name.
    let heard = |rt: &Runtime<Phantom>| {
        let tree = format!("{:?}", rt.accessibility_tree());
        (0..8).map(|i| tree.matches(&format!("Torrent {i:03}")).count()).collect::<Vec<_>>()
    };
    press(&mut rt, Key::Down, false);
    wait(&mut rt, 2.0);
    let rested = heard(&rt);
    press(&mut rt, Key::Up, false);
    wait(&mut rt, 2.0);
    press(&mut rt, Key::Down, false);
    rt.frame(FRAME);
    rt.frame(FRAME);
    let copies = rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("on-the-mark"));
    let copies: Vec<_> = copies.collect();
    assert!(!copies.is_empty(), "there are second copies");
    assert!(copies.iter().all(|e| !e.focusable), "none takes the focus");
    assert_eq!(heard(&rt), rested);
    // A click on the row the bar is coming to goes to the row itself.
    tap(&mut rt, "rows/4");
    assert_eq!(rt.state.table.cursor(), Some("4"));
}
