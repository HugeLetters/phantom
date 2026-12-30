//! The divider between the list and the details pane (design/ui-kit.md §2, part 10): in every style the
//! hover its slot is told of is where a press starts the drag, and the drag lasts until it's let go.
//! Phantom Thieves shows its plate only then.

use rune::{Key, KeyEvent, Mods, Runtime};

use super::asleep::Asleep;
use super::progress::in_style;
use super::wired::every_style;
use super::{FRAME, app, settle, tap, torrent, wait};
use crate::model::Phantom;
use crate::model::zoom::{Zoom, Zooms};
use crate::service::MemoryService;
use crate::style::AppStyle;
use crate::style::reload::BOTH;
use crate::style::thieves::THIEVES;
use crate::ui::divider::DIVIDERS;

/// A long list in `style`, one selected, with room to drag the divider both ways.
fn window(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut torrents: Vec<_> = (0..60).map(|i| torrent(i, &format!("Torrent {i}"))).collect();
    for t in &mut torrents {
        (t.status, t.download_bytes_per_sec) = (proto::Status::Paused, 0);
    }
    let files = (0..20).map(|index| proto::File {
        original: None,
        index,
        path: format!("{index:02} Track.flac").into(),
        size_bytes: 1 << 20,
        progress_bytes: Some(0),
        priority: proto::Priority::Normal,
        missing: false,
        mismatched: false,
        on_disk: false,
        too_big: None,
    });
    let mut rt = app(MemoryService::new().with_torrents(torrents).with_files(1, files.collect()).paused());
    in_style(&mut rt, style);
    rt.set_viewport((960.0, 640.0), 2.0);
    for _ in 0..3 {
        settle(&mut rt);
    }
    tap(&mut rt, "rows/1");
    rt.pointer_move(2.0, 2.0);
    for _ in 0..3 {
        settle(&mut rt);
    }
    rt
}

fn rect(rt: &Runtime<Phantom>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

fn middle(rt: &Runtime<Phantom>) -> (f32, f32) {
    let [x, y, w, h] = rect(rt, "divider");
    (x + w / 2.0, y + h / 2.0)
}

/// What the slot was last told: hovered, dragging, up, down.
fn told(rt: &mut Runtime<Phantom>) -> [bool; 4] {
    rt.frame(FRAME);
    rt.update(|_, _| ());
    rt.frame(FRAME);
    DIVIDERS.with(|b| *b.borrow().last().expect("a divider"))
}

/// The divider's own pixels that aren't clear, and those that are red.
fn painted(rt: &mut Runtime<Phantom>) -> (usize, usize) {
    let pixels = rt.capture_subtree_pixels("divider").expect("the window draws on the CPU");
    let red = |p: &&[u8]| p[3] > 240 && p[0] > 200 && p[1] < 40 && p[2] < 60;
    (pixels.rgba().chunks(4).filter(|p| p[3] > 0).count(), pixels.rgba().chunks(4).filter(red).count())
}

#[test]
fn in_every_style_the_divider_is_hovered_exactly_where_a_press_drags_it() {
    for style in every_style() {
        let mut rt = window(style);
        let [x, y, w, h] = rect(&rt, "divider");
        let check = |rt: &mut Runtime<Phantom>, (fx, at): (f32, f32), inside: bool| {
            let (px, py) = (x + w * fx, y + at);
            rt.pointer_move(px, py);
            let hovered = told(rt)[0];
            rt.pointer_down(px, py);
            rt.pointer_move(px, py - 20.0);
            rt.frame(FRAME);
            let drags = rt.state.prefs.dragging.is_some();
            let place = format!("{}: {at} points into the gap at {fx} of it", style.id());
            assert_eq!((hovered, drags), (inside, inside), "{place}: hovered, drags");
        };
        for at in [1.0, h / 2.0, h - 1.0] {
            for fx in [0.02, 0.5, 0.98] {
                check(&mut rt, (fx, at), true);
                // Cancelled, the drag leaves the gap where it was.
                rt.cancel_pointer();
                settle(&mut rt);
                assert_eq!(rect(&rt, "divider"), [x, y, w, h], "{}: put back", style.id());
            }
        }
        // A press there is the list's, or the pane's: each in a window of its own.
        for at in [-1.5, h + 1.5] {
            check(&mut window(style), (0.5, at), false);
        }
    }
}

/// Held, it's dragged and hovered wherever the pointer goes, past a limit and out of the window. Let go there,
/// it's neither at once, though the pointer never moved again; let go on it, it's still hovered.
#[test]
fn in_every_style_a_drag_lasts_until_its_let_go_wherever_the_pointer_is() {
    for style in every_style() {
        let at = style.id();
        let mut rt = window(style);
        assert_eq!(told(&mut rt), [false, false, true, true], "{at}: at rest it can go both ways");
        let (x, y) = middle(&rt);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x, 5.0);
        assert_eq!(told(&mut rt), [true, true, false, true], "{at}: past the top limit");
        rt.pointer_move(x, 5000.0);
        assert_eq!(told(&mut rt), [true, true, true, false], "{at}: past the bottom one");
        rt.pointer_leave();
        assert_eq!(told(&mut rt), [true, true, true, false], "{at}: out of the window");
        rt.pointer_up(x, 5000.0);
        assert_eq!(told(&mut rt), [false, false, true, false], "{at}: let go outside");

        let mut rt = window(style);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 30.0);
        rt.frame(FRAME);
        rt.pointer_up(x, y - 30.0);
        assert_eq!(told(&mut rt), [true, false, true, true], "{at}: let go on the gap");

        rt.pointer_down(x, y - 30.0);
        rt.pointer_move(x, y - 60.0);
        rt.frame(FRAME);
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        assert!(!told(&mut rt)[1], "{at}: Escape ends the drag");
    }
}

/// A dragged height is whole pixels, at any pointer position, zoomed too.
#[test]
fn a_dragged_pane_is_whole_pixels_tall() {
    for zoom in [100, 110] {
        let mut rt = window(&THIEVES);
        rt.set_viewport((1200.0, 900.0), 2.0);
        rt.update(move |s, _| *s.zoom.borrow_mut() = Zooms::new(Zoom::try_from(zoom).ok(), |_| {}));
        for _ in 0..3 {
            settle(&mut rt);
        }
        let (x, y) = middle(&rt);
        rt.pointer_down(x, y);
        let mut heights = Vec::new();
        for i in 1..20 {
            rt.pointer_move(x, y - i as f32 * 1.37);
            rt.frame(FRAME);
            heights.push(rt.state.prefs.dragging.expect("dragged") * 2.0 * zoom as f32 / 100.0);
        }
        assert!(heights.iter().all(|h| (h - h.round()).abs() < 0.01), "{zoom}%: {heights:?}");
        assert!(heights.windows(2).any(|h| h[0] != h[1]), "{zoom}%: it moves: {heights:?}");
    }
}

#[test]
fn phantom_thieves_shows_its_plate_only_under_the_pointer_and_red_in_a_drag() {
    let mut rt = window(&THIEVES);
    let (x, y) = middle(&rt);
    assert_eq!(painted(&mut rt), (0, 0), "nothing at rest");
    rt.pointer_move(x - 300.0, y);
    wait(&mut rt, 1.0);
    let (hovered, copy) = painted(&mut rt);
    assert!(hovered > 1000, "the plate: {hovered} pixels");
    rt.pointer_down(x - 300.0, y);
    rt.pointer_move(x - 300.0, 5.0);
    rt.pointer_leave();
    wait(&mut rt, 1.0);
    let (held, red) = painted(&mut rt);
    assert!(held > 1000 && red > copy + 500, "red, out of the window: {held} pixels, {red} red, {copy} before");
    rt.pointer_up(x - 300.0, 5.0);
    wait(&mut rt, 1.0);
    assert_eq!(painted(&mut rt), (0, 0), "gone once it's let go");
}

#[test]
fn phantom_thieves_plate_fades_without_building_the_view_and_asks_for_no_frame_once_there() {
    let mut rt = window(&THIEVES);
    // The chosen row's sliver never rests: out of sight it asks for nothing.
    rt.wheel(400.0, 200.0, -900.0);
    settle(&mut rt);
    let (x, y) = middle(&rt);
    let mut window = Asleep::new(rt, 3.0, |s| &s.screen.locals);
    assert!(window.pass(1.0) < 3, "at rest");
    let views = window.rt.state.screen.locals.views();
    window.rt.pointer_move(x, y);
    window.handle();
    let mut seen = vec![painted(&mut window.rt).0];
    let mut frames = 0;
    for _ in 0..20 {
        frames += window.pass(FRAME * 1.01);
        seen.push(painted(&mut window.rt).0);
    }
    assert!(frames > 5, "it fades over some frames, not {frames}");
    let built = window.rt.state.screen.locals.views() - views;
    assert!(built <= 3, "the view was built {built} times in {frames} frames");
    assert!(seen.last() > Some(&1000), "it's there: {seen:?}");
    window.pass(1.0);
    assert!(window.pass(1.0) < 3, "at rest, shown");
}

#[test]
fn under_reduce_motion_the_plate_is_there_and_gone_in_one_frame() {
    let mut rt = window(&THIEVES);
    rt.set_system_reduced_motion(true);
    wait(&mut rt, 0.5);
    let (x, y) = middle(&rt);
    rt.pointer_move(x, y);
    rt.frame(FRAME);
    let first = painted(&mut rt);
    assert!(first.0 > 1000, "whole in the first frame: {first:?}");
    wait(&mut rt, 1.0);
    assert_eq!(painted(&mut rt), first, "and still");
    rt.pointer_move(x, y - 100.0);
    rt.frame(FRAME);
    assert_eq!(painted(&mut rt), (0, 0), "gone in the first frame");
}

/// Where the grip is in the divider, from its left to its right in points, and how much light its middle has: what's
/// brightest in the middle of the gap's height.
fn bar(rt: &mut Runtime<Phantom>) -> ([f32; 2], u32) {
    let pixels = rt.capture_subtree_pixels("divider").expect("the window draws on the CPU");
    let (w, h) = (pixels.size().0 as usize, pixels.size().1 as usize);
    let row: Vec<u32> = pixels.rgba().chunks(4).skip(h / 2 * w).take(w).map(|p| u32::from(p[3])).collect();
    let (from, to) = (row.iter().position(|a| *a > 0), row.iter().rposition(|a| *a > 0));
    let (from, to) = (from.expect("a grip"), to.expect("a grip"));
    let x = rect(rt, "divider")[0];
    ([x + from as f32 / 2.0, x + (to + 1) as f32 / 2.0], row[(from + to) / 2])
}

/// Persona 3 Reload's: the same small bar, brighter pointed at and dragged, at once under Reduce Motion.
#[test]
fn in_persona_3_reload_the_grip_is_brighter_under_the_pointer_and_brightest_dragged() {
    for look in BOTH {
        for reduced in [false, true] {
            let mut rt = window(look);
            rt.set_system_reduced_motion(reduced);
            wait(&mut rt, 0.3);
            let waits = if reduced { 2.5 * FRAME } else { 0.4 };
            let (x, y) = middle(&rt);
            let (place, rest) = bar(&mut rt);
            assert_eq!(place, [462.0, 498.0], "{look}: in the window's middle");
            // Anywhere on the gap, not only on the bar.
            rt.pointer_move(x - 300.0, y);
            wait(&mut rt, waits);
            let (_, pointed) = bar(&mut rt);
            rt.pointer_down(x - 300.0, y);
            rt.pointer_move(x - 300.0, y - 30.0);
            wait(&mut rt, waits);
            let (at, dragged) = bar(&mut rt);
            assert!(rest > 100 && pointed > rest + 30 && dragged > pointed + 30, "{look}: {rest} {pointed} {dragged}");
            assert_eq!(at, place, "{look}: it stays there");
            rt.pointer_up(x - 300.0, y - 30.0);
            rt.pointer_move(2.0, 2.0);
            wait(&mut rt, waits);
            assert_eq!(bar(&mut rt), (place, rest), "{look}: let go");
        }
    }
}

/// A long name's white bar reaches past the window's middle: the grip is clear of it, and the whole gap still drags.
#[test]
fn in_persona_3_reload_a_long_name_leaves_the_grip_whole() {
    for look in BOTH {
        let mut rt = window(look);
        rt.update(|s, _| s.torrents.iter_mut().for_each(|t| t.name = Some("A.Name.That.Reaches.Past.The.Middle".into())));
        settle(&mut rt);
        wait(&mut rt, 0.5);
        let (place, _) = bar(&mut rt);
        let name = rect(&rt, "details-name");
        assert!(place[0] > name[0] + name[2] + 30.0, "{look}: {place:?} clear of {name:?}");
        assert!(place[1] < 950.0 && place[1] - place[0] == 36.0, "{look}: {place:?} whole");
        let (x, y) = middle(&rt);
        rt.pointer_down(x, y);
        rt.pointer_move(x, y - 20.0);
        rt.frame(FRAME);
        assert!(rt.state.prefs.dragging.is_some(), "{look}: in the window's middle it drags too");
    }
}
