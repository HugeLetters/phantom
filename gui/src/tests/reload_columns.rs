//! The list's column titles in Persona 3 Reload's two styles (#12): the triangle behind the one it's sorted by, and the box on
//! one that's pointed at, pressed or dragged.

use rune::Runtime;
use rune_kit::SortDir;

use super::asleep::Asleep;
use super::progress::in_style;
use super::{FRAME, app, settle, tap, wait, with_an_album};
use crate::model::Phantom;
use crate::model::layout::Column;
use crate::style::reload::{BOTH, DARK_HOUR, FULL_MOON, Reload};

/// Each style, with the color of its triangle.
static LOOKS: [(&Reload, [u8; 3]); 2] = [(&FULL_MOON, [0x1a, 0x69, 0xff]), (&DARK_HOUR, [0x0c, 0x85, 0x3a])];

fn window(look: &'static Reload) -> Runtime<Phantom> {
    let mut rt = app(with_an_album().paused());
    in_style(&mut rt, look);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    settle(&mut rt);
    rt
}

/// Where the title of `column` takes the pointer.
fn title(rt: &Runtime<Phantom>, column: Column) -> [f32; 4] {
    let path = format!("table/header/{}/inner/title/place", column.id());
    rt.elements().into_iter().find(|e| !e.exiting && e.path.ends_with(&path)).unwrap_or_else(|| panic!("no {path}")).rect
}

fn middle([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2.0, y + h / 2.0)
}

/// How much light there is at a point of the window.
fn light(rt: &mut Runtime<Phantom>, x: f32, y: f32) -> u32 {
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let at = (y * 2.0) as usize * pixels.size().0 as usize + (x * 2.0) as usize;
    pixels.rgba()[at * 4..at * 4 + 3].iter().map(|c| u32::from(*c)).sum()
}

/// How wide `color` is in the window, all of it counted, in each pixel row where there's any, and the first of those.
fn seen(rt: &mut Runtime<Phantom>, color: [u8; 3]) -> (usize, Vec<usize>) {
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let wide = pixels.size().0 as usize;
    let counted = |row: &[u8]| row.chunks(4).filter(|p| p[..3] == color).count();
    let rows: Vec<_> = pixels.rgba().chunks(wide * 4).map(counted).collect();
    let first = rows.iter().position(|n| *n > 0).unwrap_or(0);
    (first, rows.into_iter().filter(|n| *n > 0).collect())
}

#[test]
fn a_triangle_behind_the_sorted_title_points_the_way_it_sorts() {
    for (look, color) in LOOKS {
        let mut rt = window(look);
        let mut ways = Vec::new();
        for _ in 0..2 {
            let (x, y) = middle(title(&rt, Column::Size));
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.pointer_move(400.0, 400.0);
            settle(&mut rt);
            let way = rt.state.table.sort().filter(|(by, _)| *by == Column::Size.id()).expect("sorted by it").1;
            let (top, rows) = seen(&mut rt, color);
            let [_, y, _, h] = title(&rt, Column::Size);
            assert!(top as f32 >= y * 2.0 && (top + rows.len()) as f32 <= (y + h + 4.0) * 2.0, "{look}: in the header");
            let (head, foot) = (rows[2], rows[rows.len() - 3]);
            assert!(rows.len() > 50, "{look}: as tall as the header: {rows:?}");
            match way {
                SortDir::Ascending => assert!(foot > head + 120, "{look}: up: {rows:?}"),
                SortDir::Descending => assert!(head > foot + 120, "{look}: down: {rows:?}"),
            }
            ways.push(way);
        }
        assert_ne!(ways[0], ways[1], "{look}: each way once");
    }
}

/// The files in the details pane have titles of the same names.
#[test]
fn the_pane_with_the_files_leaves_the_lists_titles_as_they_are() {
    for (look, color) in LOOKS {
        let mut rt = window(look);
        rt.update(|s, _| crate::model::sort_by(s, Column::Size));
        settle(&mut rt);
        let alone = seen(&mut rt, color);
        assert!(!alone.1.is_empty(), "{look}");
        tap(&mut rt, "rows/1");
        rt.pointer_move(2.0, 2.0);
        wait(&mut rt, 1.0);
        assert!(rt.find("files").is_some(), "{look}: the pane is open");
        assert_eq!(seen(&mut rt, color), alone, "{look}");
    }
}

/// What the box does to the light of a spot beside the title's words: at rest, pointed at, pressed, dragged, and let go away
/// from it. Each `waits` this long.
fn steps(look: &'static Reload, reduced: bool, waits: f64) -> [u32; 5] {
    let mut rt = window(look);
    rt.set_system_reduced_motion(reduced);
    wait(&mut rt, 0.2);
    let at = |rt: &mut Runtime<Phantom>| {
        wait(rt, waits);
        let [x, y, _, h] = title(rt, Column::Size);
        light(rt, x + 5.0, y + h / 2.0)
    };
    let (x, y) = middle(title(&rt, Column::Size));
    let rest = at(&mut rt);
    rt.pointer_move(x, y);
    let pointed = at(&mut rt);
    rt.pointer_down(x, y);
    let pressed = at(&mut rt);
    // Past the slop, not past another column.
    rt.pointer_move(x + 6.0, y);
    let dragged = at(&mut rt);
    rt.pointer_up(x + 6.0, y);
    rt.pointer_move(400.0, 400.0);
    [rest, pointed, pressed, dragged, at(&mut rt)]
}

#[test]
fn its_box_is_brighter_with_each_of_pointed_at_pressed_and_dragged() {
    for look in BOTH {
        let [rest, pointed, pressed, dragged, after] = steps(look, false, 0.3);
        assert!(pointed > rest + 30 && pressed > pointed + 30 && dragged > pressed + 30, "{look}: {rest} {pointed} {pressed} {dragged}");
        assert_eq!(after, rest, "{look}: nothing is left of it");
    }
}

#[test]
fn under_reduce_motion_its_box_is_there_in_a_frame_or_two() {
    for look in BOTH {
        assert_eq!(steps(look, true, 2.5 * FRAME), steps(look, false, 0.3), "{look}");
    }
}

#[test]
fn once_there_it_asks_for_no_frame() {
    let mut rt = window(&FULL_MOON);
    let (x, y) = middle(title(&rt, Column::Size));
    rt.pointer_move(2.0, 2.0);
    settle(&mut rt);
    let mut window = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    assert!(window.pass(1.0) < 3, "at rest");
    window.rt.pointer_move(x, y);
    window.handle();
    assert!(window.pass(0.2) > 2, "it comes");
    window.pass(1.0);
    assert!(window.pass(1.0) < 3, "there");
}
