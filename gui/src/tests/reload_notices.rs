//! The notices in Persona 3 Reload's two styles (#12): the arrow and the count on the bar, how the open notice comes and
//! goes, and the other floats, which leave exactly as Rune has them.

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::floats::Desk;
use super::progress::in_style;
use super::{FRAME, app, settle, torrent, wait};
use crate::model::Phantom;
use crate::notice::Notice;
use crate::service::MemoryService;
use crate::style::reload::{BOTH, DARK_HOUR, FULL_MOON};
use crate::style::setting::{Setting, Values};
use crate::style::{AppStyle, Built, Style};

/// Full Moon with its floats' exit left to Rune.
struct Runes;

impl AppStyle for Runes {}

impl Style for Runes {
    fn id(&self) -> &'static str {
        "runes"
    }
    fn name(&self) -> &'static str {
        "Runes"
    }
    fn settings(&self) -> &'static [Setting] {
        FULL_MOON.settings()
    }
    fn fonts(&self) -> &'static [&'static [u8]] {
        FULL_MOON.fonts()
    }
    fn build(&self, settings: &Values, parent: crate::style::Parent) -> Built {
        let mut built = FULL_MOON.build(settings, parent);
        built.blocks.backdrop.exit = None;
        built
    }
}

/// The most any channel of any point of the two windows differs by, each as strong as it shows.
fn apart<A: 'static, B: 'static>(a: &mut Runtime<A>, b: &mut Runtime<B>) -> u8 {
    let [a, b] = [a.capture_subtree_pixels("kit-root"), b.capture_subtree_pixels("kit-root")].map(|p| p.expect("it draws on the CPU"));
    let (a, b) = (a.rgba(), b.rgba());
    assert_eq!(a.len(), b.len());
    let shown = |p: &[u8], i: usize| if i == 3 { p[3] } else { (u16::from(p[i]) * u16::from(p[3]) / 255) as u8 };
    let points = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).filter(|(a, b)| a != b);
    points.flat_map(|(a, b)| (0..4).map(move |i| shown(a, i).abs_diff(shown(b, i)))).max().unwrap_or(0)
}

/// How long to look: past the end of the fade.
const FRAMES: usize = 26;

/// They're the same in every frame it comes and goes in, but for how the edges of letters round, and but the first it leaves in:
/// a style isn't told that one is that.
fn assert_same(most: &[u8], what: &str) {
    let first = most[FRAMES];
    let others = most.iter().enumerate().filter(|(i, _)| *i != FRAMES);
    assert!(others.clone().all(|(_, m)| *m <= 8) && first < 24, "{what}: {most:?}");
}

/// A tooltip and a refusal, opened and closed, in every frame of it.
#[test]
fn a_small_float_leaves_exactly_as_runes_fade_has_it() {
    let mut both = [Desk::new(&FULL_MOON), Desk::new(&Runes)];
    for by in 0..2_usize {
        let mut most = Vec::new();
        for open in [true, false] {
            both.iter_mut().for_each(|d| {
                d.set(|s| match by {
                    0 => s.tip = open.then_some("one"),
                    _ => s.refusal = open,
                });
            });
            for _ in 0..FRAMES {
                let [a, b] = &mut both;
                most.push(apart(&mut a.0, &mut b.0));
                both.iter_mut().for_each(|d| d.frames(1));
            }
        }
        assert_same(&most, ["a tip", "a refusal"][by]);
    }
}

fn window(style: &'static dyn AppStyle) -> Runtime<Phantom> {
    let mut rt = app(MemoryService::new().with_torrents(vec![torrent(1, "A")]));
    in_style(&mut rt, style);
    settle(&mut rt);
    rt.state.screen.locals.hold_turning(true);
    settle(&mut rt);
    rt
}

/// The same in the app, in some of the frames, as a window takes long to draw: what `opens` opens and Escape closes.
fn leaves_as_runes(what: &str, opens: fn(&mut Runtime<Phantom>)) {
    const LOOKED: [usize; 7] = [0, 1, 2, 5, 9, 15, 20];
    let mut both = [&FULL_MOON as &'static dyn AppStyle, &Runes].map(window);
    for open in [true, false] {
        for rt in &mut both {
            if open {
                opens(rt);
            } else {
                rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
            }
            rt.frame(FRAME);
        }
        for frame in 0..FRAMES {
            if LOOKED.contains(&frame) {
                let [a, b] = &mut both;
                let (apart, most) = (apart(a, b), if !open && frame == 0 { 24 } else { 8 });
                assert!(apart <= most, "{what}, open: {open}: {apart} in frame {frame}");
            }
            both.iter_mut().for_each(|rt| _ = rt.frame(FRAME));
        }
    }
}

#[test]
fn the_palette_leaves_exactly_as_runes_fade_has_it() {
    leaves_as_runes("the palette", |rt| rt.key(crate::shortcuts::keys(crate::commands::InApp::Palette)[0].event()));
}

#[test]
fn a_menu_leaves_exactly_as_runes_fade_has_it() {
    leaves_as_runes("a menu", |rt| {
        let (x, y) = rt.find("1/name").expect("the row");
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
    });
}

/// How many points of the window are exactly `color`.
fn points(rt: &mut Runtime<Phantom>, color: [u8; 3]) -> usize {
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    pixels.rgba().chunks(4).filter(|p| p[..3] == color).count()
}

/// The bar's one notice has an arrow, whose flat copy comes out in the look's edge color under the pointer and is covered
/// again once it's pressed; with an error among several, a red count.
#[test]
fn the_bars_arrow_has_its_copy_and_a_waiting_error_fills_the_count() {
    for (style, copy) in [(&FULL_MOON, [0xff, 0x14, 0x50]), (&DARK_HOUR, [0xff, 0xe6, 0x00])] {
        let mut rt = window(style);
        rt.update(|s, _| s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny")));
        settle(&mut rt);
        let rest = points(&mut rt, copy);
        let (x, y) = rt.find("notice-text").expect("the bar has it");
        rt.pointer_move(x, y);
        wait(&mut rt, 0.3);
        let pointed = points(&mut rt, copy);
        assert!(pointed > rest, "{style}: {rest} then {pointed}");
        rt.pointer_down(x, y);
        wait(&mut rt, 0.3);
        assert_eq!(points(&mut rt, copy), rest, "{style}: it lies on its copy");
        rt.pointer_move(2.0, 300.0);
        rt.pointer_up(2.0, 300.0);
        wait(&mut rt, 0.3);
        let red = [0xe0, 0x10, 0x30];
        assert_eq!(points(&mut rt, red), 0, "{style}");
        rt.update(|s, _| s.bar.tell(Notice::error("Couldn't rename the torrent")));
        settle(&mut rt);
        assert!(points(&mut rt, red) > 200, "{style}: {}", points(&mut rt, red));
    }
}

/// The edge uncovers it from its left over a few frames, and it answers all the while; closed, it's eaten away in as many,
/// and opened again midway it's live at once.
#[test]
fn the_open_notice_is_uncovered_and_eaten_away_and_answers_throughout() {
    for style in BOTH {
        let mut d = Desk::new(style);
        d.set(|s| s.popover = true);
        d.rest();
        let rect = d.all("notices-panel")[0].0;
        let near = |d: &mut Desk, across: f32| d.drawn([rect[0] + across * rect[2], rect[1], rect[2], rect[3]]);
        let (left, right) = (near(&mut d, 0.0), near(&mut d, 0.9));
        d.escape();
        d.rest();
        let gone = [near(&mut d, 0.0), near(&mut d, 0.9)];
        assert!(gone[0] != left && gone[1] != right, "{style}");

        d.set(|s| s.popover = true);
        d.frames(2);
        assert!(!d.all("notices-panel")[0].1, "{style}: it answers");
        assert_eq!(near(&mut d, 0.0), left, "{style}: uncovered from its left");
        assert_ne!(near(&mut d, 0.9), right, "{style}: not all at once");
        d.frames(9);
        assert_eq!(near(&mut d, 0.9), right, "{style}: there");

        d.set(|s| s.popover = false);
        d.frames(5);
        assert!(d.all("notices-panel").iter().all(|(_, inert)| *inert), "{style}");
        d.set(|s| s.popover = true);
        assert!(d.all("notices-panel").iter().any(|(_, inert)| !*inert), "{style}: opened again it's live at once");
        d.frames(8);
        assert_eq!([near(&mut d, 0.0), near(&mut d, 0.9)], [left, right], "{style}: whole again");
        d.set(|s| s.popover = false);
        d.frames(11);
        assert_eq!([near(&mut d, 0.0), near(&mut d, 0.9)], gone, "{style}: gone by then");
    }
}

/// The bright strip that uncovers it and the rims of the circles that close it end where it does, its point included.
#[test]
fn what_uncovers_and_closes_the_open_notice_is_cut_to_it() {
    for (style, inks) in [(&FULL_MOON, [[0x6b, 0xf5, 0xff], [0xb4, 0xfd, 0xff]]), (&DARK_HOUR, [[0x7d, 0xff, 0x8e], [0xb9, 0xe0, 0x4a]])] {
        let mut d = Desk::new(style);
        d.set(|s| s.popover = true);
        d.rest();
        let [x, y, w, h] = d.all("notices-panel")[0].0;
        d.set(|s| s.popover = false);
        d.rest();
        // How many points in the ink are in its box, and out of it and of its point's band.
        let seen = |d: &mut Desk, ink: [u8; 3]| {
            let picture = d.0.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
            let wide = picture.size().0 as usize;
            let mut seen = [0; 2];
            for (i, _) in picture.rgba().chunks(4).enumerate().filter(|(_, p)| p[..3] == ink && p[3] == 255) {
                let (px, py) = ((i % wide) as f32, (i / wide) as f32);
                let within = px >= x - 1.0 && px <= x + w && py >= y - 1.0 && py <= y + h + 12.0;
                seen[usize::from(!within)] += 1;
            }
            seen
        };
        for (open, ink) in [(true, inks[0]), (false, inks[1])] {
            let rest = seen(&mut d, ink)[1];
            d.set(|s| s.popover = open);
            let mut most = 0;
            for _ in 0..12 {
                d.frames(1);
                let [within, out] = seen(&mut d, ink);
                assert_eq!(out, rest, "{style}, open: {open}");
                most = most.max(within);
            }
            assert!(most > 20, "{style}, open: {open}: it's drawn: {most}");
            d.rest();
        }
    }
}

#[test]
fn under_reduce_motion_the_open_notice_is_there_and_gone_at_once() {
    for style in BOTH {
        let mut d = Desk::new(style);
        d.0.set_system_reduced_motion(true);
        d.frames(3);
        d.set(|s| s.popover = true);
        d.frames(1);
        let rect = d.all("notices-panel")[0].0;
        let at = [rect[0] + 0.9 * rect[2], rect[1], rect[2], rect[3]];
        let shown = d.drawn(at);
        d.rest();
        assert_eq!(d.drawn(at), shown, "{style}");
        d.set(|s| s.popover = false);
        d.frames(1);
        assert!(d.all("notices-panel").is_empty(), "{style}: nothing leaves");
    }
}

/// ‹ and › answer while it still opens.
#[test]
fn the_next_notice_can_be_asked_for_as_it_opens() {
    for style in BOTH {
        let mut rt = rune::App::new(crate::spec()).headless_runtime((960.0, 540.0), Env { system_dark: true, scale: 2.0 });
        rt.state = Phantom::new(Box::new(MemoryService::new()));
        in_style(&mut rt, style);
        rt.frame(FRAME);
        rt.update(|s, _| {
            s.bar.tell(Notice::new("Added the first").with_text("One"));
            s.bar.tell(Notice::new("Added the second").with_text("Two"));
        });
        settle(&mut rt);
        rt.update(|s, _| s.bar.press());
        rt.frame(FRAME);
        rt.frame(FRAME);
        let at = |rt: &Runtime<Phantom>| rt.state.bar.shown().map(|(_, at, _)| at);
        assert_eq!(at(&rt), Some(0));
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(FRAME);
        assert_eq!(at(&rt), Some(1), "{style}");
    }
}

/// The count over the open notice leans to the right: it's as clear of the arrow after it as of the one before.
#[test]
fn the_count_over_the_open_notice_is_clear_of_both_arrows() {
    for style in BOTH {
        let mut rt = window(style);
        rt.update(|s, _| {
            s.bar.tell(Notice::new("Added the torrent").with_text("Big Buck Bunny"));
            s.bar.tell(Notice::error("Couldn't rename the torrent"));
            s.bar.press();
        });
        wait(&mut rt, 1.0);
        let [older, place] = ["notice-older", "notice-place"].map(|key| super::generated::rect_of(&rt, key).expect("it's open"));
        let last = rt.elements().into_iter().filter(|e| e.path.contains("notice-place") && e.text.is_some());
        let end = last.map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
        assert!(end > place[0] && older[0] - end >= 4.0, "{style}: the count ends at {end}, the arrow starts at {}", older[0]);
    }
}

/// Where a point of the open notice is in `ink`, from its top left corner and from its bottom right one, along its edge.
fn slabs(rt: &mut Runtime<Phantom>, ink: [u8; 3]) -> ([f32; 4], [bool; 4]) {
    let rect @ [x, y, w, h] = super::generated::rect_of(rt, "notices-panel").expect("it's open");
    let pixels = rt.capture_subtree_pixels("kit-root").expect("the window draws on the CPU");
    let (wide, rgba) = (pixels.size().0 as usize, pixels.rgba());
    let scale = wide as f32 / 960.0;
    let at = |px: f32, py: f32| {
        let i = ((py * scale) as usize * wide + (px * scale) as usize) * 4;
        rgba[i..i + 3] == ink
    };
    // Just inside the edge at the two corners with a slab, and at the two without.
    (rect, [at(x + 4.0, y + 4.0), at(x + w - 4.0, y + h - 4.0), at(x + w - 4.0, y + 4.0), at(x + 4.0, y + h - 4.0)])
}

/// The dialogs' slabs lie at its corners in the first frame of a lower notice and of a higher one alike.
#[test]
fn the_slabs_stay_at_the_corners_as_the_next_notice_is_higher() {
    for (style, ink) in [(&FULL_MOON, [0x00, 0x16, 0xe9]), (&DARK_HOUR, [0x07, 0x5d, 0x29])] {
        let mut rt = window(style);
        rt.update(|s, _| {
            s.bar.tell(Notice::error("Couldn't rename the torrent").with_text("The disk is full"));
            s.bar.tell(Notice::new("Nothing to undo"));
            s.bar.press();
        });
        wait(&mut rt, 1.0);
        let (low, corners) = slabs(&mut rt, ink);
        assert_eq!(corners, [true, true, false, false], "{style}");
        rt.key(KeyEvent { key: Key::Right, mods: Mods::default() });
        rt.frame(FRAME);
        let (high, corners) = slabs(&mut rt, ink);
        assert!(high[3] > low[3] + 10.0 && (high[1] + high[3] - low[1] - low[3]).abs() < 0.6, "{style}: {low:?} then {high:?}");
        assert_eq!(corners, [true, true, false, false], "{style}: at once");
    }
}
