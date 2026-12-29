//! Settings in Phantom Thieves scroll under the tabs and end along a slanted edge (design/ui-kit.md §2, part 1): the
//! edge cuts the rows the same whatever the line along it does, what's cut away takes no press, and the
//! keyboard brings a row clear of it.

use rune::{Key, KeyEvent, Mods, Pixels, Runtime, TitlebarAction};

use super::asleep::Asleep;
use super::grounds::settings_window;
use super::{FRAME, focus_path, settle};
use crate::model::settings::{SettingsWindow, Tab, show_tab};
use crate::model::zoom::Step;
use crate::scenes::SETTINGS;
use crate::style::saved::{Name, SavedTheme};
use crate::style::thieves::{THIEVES, page_cut::Edge};
use crate::style::{Look, ThemeHalf};

const SIZES: [(f32, f32); 4] = [(640.0, 320.0), (720.0, 600.0), (960.0, 600.0), (1600.0, 1000.0)];
/// Rows of one line; a card of several lines over them; a heading, buttons and chips.
const PAGES: [&str; 3] = ["settings", "settings-network-reach-local-network", "settings-presets"];
/// How far below the edge the line and its shadow reach.
const LINE: f32 = 7.0;

fn window(scene: &str, size: (f32, f32), zoom: usize) -> Runtime<SettingsWindow> {
    let (_, set) = SETTINGS.iter().find(|(name, _)| *name == scene).expect("the scene");
    let mut rt = settings_window(*set, &THIEVES);
    if scene == PAGES[2] {
        // More than fit in the largest window.
        let theme = rt.state.saved.list()[0].theme.clone();
        let named = |i| SavedTheme { name: Name::parse(&format!("Theme {i}")).expect("a name"), theme: theme.clone() };
        rt.state.saved.set((0..24).map(named).collect());
    }
    for _ in 0..zoom {
        rt.state.zoom.borrow_mut().step(Step::In);
    }
    rt.set_viewport(size, 1.0);
    // The focus's ring isn't what's looked at.
    rt.update(|_, tx| tx.blur());
    settle(&mut rt);
    settle(&mut rt);
    rt
}

fn rect<S: 'static>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}")).rect
}

fn scrolled(rt: &Runtime<SettingsWindow>) -> f32 {
    // Told of what's in a scroll box, not of the box.
    let page = |key: &str| key.starts_with("tab-page-");
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(page)).expect("the page").scrolled[1]
}

fn edge(rt: &Runtime<SettingsWindow>) -> Edge {
    let look = Look::build(&ThemeHalf::defaults(&THIEVES)).ui;
    Edge::new(rect(rt, "kit-root")[2], rect(rt, "settings-tabs"), crate::ui::HEADER + look.spacing().page_top)
}

/// The page scrolled to `at`, or its end, in one frame, with the line where that leaves it.
fn scroll(rt: &mut Runtime<SettingsWindow>, at: f32) {
    let [x, y, w, h] = rect(rt, "kit-root");
    let by = scrolled(rt) - at;
    rt.wheel(x + w / 2.0, y + h - 5.0, by);
    rt.frame(FRAME);
}

/// [`scroll`], and the line is as that leaves it.
fn rest_at(rt: &mut Runtime<SettingsWindow>, at: f32) {
    scroll(rt, at);
    rt.frame(FRAME);
    settle(rt);
}

fn picture(rt: &mut Runtime<SettingsWindow>) -> Pixels {
    rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU")
}

/// The first point, across and down in pixels, where the two differ by more than a rounding, of those `within`
/// says count by where they are across and how far below the edge.
fn differ(rt: &Runtime<SettingsWindow>, a: &Pixels, b: &Pixels, within: impl Fn(f32, f32) -> bool) -> Option<[usize; 2]> {
    let (edge, wide) = (edge(rt), a.size().0 as usize);
    let scale = a.size().0 as f32 / rect(rt, "kit-root")[2];
    let differs = |(p, q): (&[u8], &[u8])| p.iter().zip(q).any(|(p, q)| p.abs_diff(*q) > 3);
    let (a, b) = (a.rgba(), b.rgba());
    let points = a.chunks(4).zip(b.chunks(4)).enumerate().filter(|(_, pair)| differs(*pair));
    points.map(|(i, _)| [i % wide, i / wide]).find(|[x, y]| {
        // Both of the pixel's edges.
        let x = (*x as f32 + 0.5) / scale;
        let at = edge.at(x);
        within(x, *y as f32 / scale - at) && within(x, (*y + 1) as f32 / scale - at)
    })
}

/// Above the edge there's only what's there at rest, at every offset, with the line there or not; and
/// below it the rows are drawn the same, whatever the line does.
#[test]
fn the_cut_is_the_same_whatever_the_line_does() {
    let runs = [(PAGES[1], SIZES[0], 0), (PAGES[2], SIZES[1], 0), (PAGES[1], SIZES[2], 3), (PAGES[2], SIZES[3], 0)];
    std::thread::scope(|threads| {
        for (page, size, zoom) in runs {
            threads.spawn(move || {
                let mut rt = window(page, size, zoom);
                let rest = picture(&mut rt);
                let mut fast = Vec::new();
                // A slow start over the threshold, a flick down, and one back up.
                for at in [8.0, 14.0, 154.0, 192.0, 40.0, 3.0] {
                    scroll(&mut rt, at);
                    fast.push((scrolled(&rt), picture(&mut rt)));
                }
                for (at, seen) in fast {
                    let shown = |what: &str| format!("{page} at {size:?}, zoom {zoom}, {at} down: {what}");
                    let above = differ(&rt, &rest, &seen, |_, below| below < -0.2);
                    assert_eq!(above, None, "{}", shown("a row above the edge"));
                    rest_at(&mut rt, at);
                    let still = picture(&mut rt);
                    assert_eq!(differ(&rt, &rest, &still, |_, below| below < -0.2), None, "{}", shown("a row above the edge, at rest"));
                    assert_eq!(differ(&rt, &still, &seen, |_, below| below > LINE), None, "{}", shown("rows cut by the line's place"));
                }
            });
        }
    });
}

/// Above the edge is the window's own poster, its stars with it: what a window with no page shows. The stars are drawn
/// once, so they can't part along the edge. (A test runs no shader and sees them as one grey, not the shard's black.)
#[test]
fn above_the_edge_is_the_windows_own_poster() {
    for size in SIZES {
        let mut bare = window(PAGES[2], size, 0);
        bare.update(|s, _| s.sheet = None);
        settle(&mut bare);
        let poster = picture(&mut bare);
        let mut rt = window(PAGES[2], size, 0);
        let [left, _, wide, _] = rect(&rt, "settings-tabs");
        // The tabs' plates reach a little past their box.
        let tabs = left - 24.0..left + wide + 24.0;
        for at in [0.0, 9.0, 60.0, 130.0] {
            rest_at(&mut rt, at);
            let seen = picture(&mut rt);
            let first = differ(&rt, &poster, &seen, |x, below| !tabs.contains(&x) && below < -0.2);
            assert_eq!(first, None, "{size:?}, {at} down");
            let stars = rt.element_shaders();
            assert_eq!(stars.len(), 1, "{size:?}, {at} down: one drawing of the stars");
            assert_eq!(stars[0].logical_size[1], size.1, "{size:?}, {at} down: from the window's top to its foot");
        }
    }
}

/// Scrolled slowly, the line shows before the edge cuts anything, on every page.
#[test]
fn nothing_is_cut_before_the_line_shows() {
    let out = crate::style::thieves::page_cut::block(Default::default()).past[0];
    let network = (PAGES[1], SIZES[0], 0, Tab::Network);
    // All of it fits the smallest window there is, so a lower one.
    let general = (PAGES[0], (640.0, 200.0), 0, Tab::General);
    let appearance = [SIZES[0], SIZES[2], SIZES[3]].map(|size| (PAGES[2], size, 0, Tab::Appearance));
    for (page, size, zoom, tab) in [network, general].into_iter().chain(appearance) {
        let mut rt = window(page, size, zoom);
        rt.update(move |s, _| show_tab(s, tab));
        settle(&mut rt);
        let rest = picture(&mut rt);
        rest_at(&mut rt, out - 0.1);
        assert!((scrolled(&rt) - (out - 0.1)).abs() < 0.05, "{tab:?} at {size:?} scrolls: {}", scrolled(&rt));
        let seen = picture(&mut rt);
        // The points right under the edge still show the poster, so no row has come to it.
        let row = differ(&rt, &rest, &seen, |_, below| (0.0..3.0).contains(&below));
        assert_eq!(row, None, "{tab:?} at {size:?}: cut with no line yet");
        rest_at(&mut rt, out + 0.1);
        assert!(rt.find("cut-line").is_some(), "{tab:?} at {size:?}: the line is there");
        rest_at(&mut rt, 0.0);
        assert!(rt.find("cut-line").is_none(), "{tab:?} at {size:?}: and gone again");
    }
}

/// Presses at (`x`, `y`) and moves off: whether that drags the window.
fn drags(rt: &mut Runtime<SettingsWindow>, x: f32, y: f32) -> bool {
    while rt.take_titlebar_action().is_some() {}
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    // Off macOS a drag starts once the pointer has moved.
    rt.pointer_move(x + 12.0, y + 12.0);
    let drags = rt.take_titlebar_action() == Some(TitlebarAction::Drag);
    rt.pointer_leave();
    rt.pointer_up(-50.0, -50.0);
    // Long enough that the next press isn't a double click.
    rt.frame(0.6);
    drags
}

/// Everything above the edge drags the window, scrolled or not, and nothing below it does.
#[test]
fn the_window_is_dragged_from_above_the_edge_and_nowhere_else() {
    for (size, at) in SIZES.into_iter().zip([60.0, 60.0, 0.0, 60.0]) {
        let mut rt = window(PAGES[2], size, 0);
        rest_at(&mut rt, at);
        let (edge, [left, _, wide, _]) = (edge(&rt), rect(&rt, "settings-tabs"));
        let right = left + wide;
        for x in [1.0, left / 2.0, left - 8.0, right + 8.0, (right + size.0) / 2.0, size.0 - 1.0] {
            let y = edge.at(x);
            for (y, inside) in [(1.0, true), (y - 1.0, true), (y + 1.5, false), (y + 12.0, false)] {
                assert_eq!(drags(&mut rt, x, y), inside, "{size:?}, {at} down, at {x}, {y}; the edge is at {}", edge.at(x));
            }
        }
    }
}

/// A row's button right of the tabs takes its click where it shows, up in what is the tabs' band; scrolled on past
/// the edge, a press there drags the window and the pointer doesn't light it.
#[test]
fn a_button_is_pressed_where_it_shows_and_not_where_its_cut_away() {
    for size in [SIZES[0], SIZES[3]] {
        let button = "save-as-open";
        let pressed = |rt: &Runtime<SettingsWindow>| rt.state.sheet.as_ref().is_some_and(|s| s.save_as.is_some());
        let mut rt = window(PAGES[2], size, 0);
        let [x, y, w, h] = rect(&rt, button);
        let (x, middle) = (x + w / 2.0, y + h / 2.0);
        let edge = edge(&rt).at(x);
        rest_at(&mut rt, middle - edge - 6.0);
        let shown = rect(&rt, button);
        let at = shown[1] + shown[3] / 2.0;
        assert!((at - edge - 6.0).abs() < 1.0 && at < 40.0, "{size:?}: shown at {at}, in the band");
        assert!(!drags(&mut rt, x, at), "{size:?}: the button's, not the window's");
        rt.pointer_move(x, at);
        rt.pointer_down(x, at);
        rt.pointer_up(x, at);
        settle(&mut rt);
        assert!(pressed(&rt), "{size:?}: pressed");

        let mut rt = window(PAGES[2], size, 0);
        rest_at(&mut rt, middle - edge + h / 2.0 + 1.0);
        let hidden = rect(&rt, button);
        let at = (hidden[1] + hidden[3] / 2.0).max(1.0);
        assert!(at < edge && drags(&mut rt, x, at), "{size:?}: cut away at {at}, a press drags the window");
        rt.pointer_down(x, at);
        rt.pointer_up(x, at);
        settle(&mut rt);
        assert!(!pressed(&rt), "{size:?}: not pressed");
        assert_eq!(rt.elements().iter().filter(|e| e.path.contains(button)).map(|e| e.hover).fold(0.0, f32::max), 0.0, "{size:?}: lit");
    }
}

/// The wheel scrolls the page from over the tabs, over the band and over a row under the edge.
#[test]
fn the_wheel_scrolls_from_over_the_tabs_and_the_band() {
    for size in [SIZES[0], SIZES[3]] {
        let mut rt = window(PAGES[2], size, 0);
        let [left, top, wide, high] = rect(&rt, "settings-tabs");
        let places = [(left + 10.0, top + high / 2.0), (left + wide / 2.0, 2.0), (left + wide - 20.0, top + high / 2.0)];
        for (x, y) in places.into_iter().chain([(20.0, 20.0), (size.0 - 12.0, 2.0), (size.0 - 40.0, 40.0)]) {
            rest_at(&mut rt, 0.0);
            rt.pointer_move(x, y);
            for way in [-15.0, -15.0, 15.0] {
                let before = scrolled(&rt);
                rt.wheel(x, y, way);
                rt.frame(FRAME);
                assert!((scrolled(&rt) - before) * way < 0.0, "{size:?}: from {x}, {y}, {before} down, by {way}");
            }
        }
    }
}

/// Tab, forth and back: the row the focus comes to is wholly in view, clear of the line and its shadow.
#[test]
fn the_keyboard_brings_a_row_clear_of_the_edge() {
    // The last is as wide as the widest, for the edge, and low, so it scrolls.
    let runs = [(PAGES[1], SIZES[0], 14), (PAGES[2], SIZES[0], 24), (PAGES[2], (SIZES[3].0, SIZES[0].1), 24)];
    std::thread::scope(|threads| {
        for (page, size, stops) in runs {
            threads.spawn(move || {
                let mut rt = window(page, size, 0);
                let edge = edge(&rt);
                let mut rows = [0, 0];
                for (back, times) in [(false, stops), (true, stops)] {
                    for _ in 0..times {
                        rt.key(KeyEvent { key: Key::Tab, mods: Mods { shift: back, ..Mods::default() } });
                        settle(&mut rt);
                        let path = focus_path(&rt).expect("something has the focus");
                        let row = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.contains("-card-row-")));
                        let Some(row) = row.into_iter().find(|e| path.starts_with(&e.path)) else { continue };
                        let [x, y, w, h] = row.rect;
                        // A plate's rim, 5 points round it.
                        let line = edge.at(x - 5.0).max(edge.at(x + w)) + LINE;
                        let place = format!("{page} at {size:?}, back: {back}, {path}: {y} to {}", y + h);
                        assert!(y - 5.0 >= line, "{place}, the line's foot at {line}");
                        assert!(y + h <= size.1 + 0.5, "{place}, out of the window");
                        rows[usize::from(back)] += 1;
                    }
                }
                assert!(rows.iter().all(|&n| n > 5), "{page} at {size:?}: {rows:?} stops in rows");
            });
        }
    });
}

/// The line is whole in the first frame the view is built in past the threshold, and gone in the first one back
/// under it: nothing comes in between, no frames are asked for at rest, and scrolling on builds nothing.
#[test]
fn the_line_comes_and_goes_at_once() {
    let mut window = Asleep::new(window(PAGES[2], SIZES[2], 0), 2.0, |s| &s.locals);
    let views = |w: &Asleep<SettingsWindow>| w.rt.state.locals.views();
    let (edge, [left, _, wide, _]) = (edge(&window.rt), rect(&window.rt, "settings-tabs"));
    let (right, width) = (left + wide, SIZES[2].0);
    let across = [1.0, left / 2.0, left - 8.0, right + 8.0, (right + width) / 2.0, width - 2.0];
    // Whether the line's middle differs from the top of the page, at each of those. Just past the threshold
    // and just under it, no row has come that far.
    let line = |rest: &Pixels, now: &Pixels| {
        let (a, b, pixels) = (rest.rgba(), now.rgba(), rest.size().0);
        let scale = pixels as f32 / width;
        across.map(|x| {
            let i = (((edge.at(x) + 1.6) * scale) as usize * pixels as usize + (x * scale) as usize) * 4;
            a[i..i + 3] != b[i..i + 3]
        })
    };
    let rest = picture(&mut window.rt);
    assert_eq!(window.pass(1.0), 0, "at the top, it sleeps");
    let [out, back] = crate::style::thieves::page_cut::block(Default::default()).past;
    for (at, there) in [(out + 0.1, true), (back - 0.1, false)] {
        let before = views(&window);
        window.rt.wheel(width / 2.0, SIZES[2].1 - 100.0, scrolled(&window.rt) - at);
        // The page moves; the next frame has the view built again.
        window.handle();
        window.handle();
        assert_eq!(views(&window), before + 1, "{at} down: built");
        assert_eq!(line(&rest, &picture(&mut window.rt)), [there; 6], "{at} down: in the first frame");
        window.pass(0.5);
        assert_eq!(line(&rest, &picture(&mut window.rt)), [there; 6], "{at} down: later");
        assert_eq!((views(&window), window.pass(1.0)), (before + 1, 0), "{at} down: at rest");
    }
    // Scrolling on, past the threshold already, builds nothing.
    window.rt.wheel(width / 2.0, SIZES[2].1 - 100.0, -30.0);
    window.handle();
    window.pass(0.5);
    let before = views(&window);
    window.rt.wheel(width / 2.0, SIZES[2].1 - 100.0, -30.0);
    window.handle();
    window.pass(0.5);
    assert_eq!(views(&window), before);
}
