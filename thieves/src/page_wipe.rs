//! A page wiped off by the slash its tab is picked with, grown to the height of the page ([SPEC: Motion](../../design/persona5/SPEC.md)):
//! a red band in off-white and black goes across, the page picked already whole and still behind it, the page left still whole
//! before it. No text ever lies on another.

use std::rc::Rc;

use rune::{BlendMode, El, Shape, el};

use super::palette::Palette;
use kit::{Pace, PageTurn, PageTurnData, Ui};

/// How long it takes across, in seconds.
const TAKES: f64 = 0.22;
/// How far its top is ahead of its foot, in its heights, and at most.
const LEANS: [f32; 2] = [0.42, 150.0];
/// The band's parts from its front to its back, in points: how wide each is at its top and at its foot.
const BAND: [[f32; 2]; 4] = [[7.0, 4.0], [44.0, 64.0], [9.0, 5.0], [5.0, 8.0]];
/// How far up behind the tabs the band goes, where what's over the page cuts it.
const OVER: f32 = 60.0;
/// How far a layer reaches past the page, for rims that lie past it.
const PAST: f32 = 40.0;

pub fn block(pal: Palette) -> PageTurn {
    PageTurn { pace: Pace::Timed(TAKES), draw: Rc::new(move |ui, d| draw(pal, ui, d)) }
}

/// The front of the band at its top and its foot, `at` of the way across a page `w` by `h`.
fn front(at: f32, [w, h]: [f32; 2], forward: bool) -> [f32; 2] {
    let lean = (h * LEANS[0]).min(LEANS[1]);
    let wide = [0, 1].map(|end| BAND.iter().map(|part| part[end]).sum::<f32>());
    let long = w + 2.0 * PAST + lean + wide[1].max(wide[0]);
    let x = -PAST + long * at;
    // It comes from the side its tab is on, its top first either way.
    if forward { [x, x - lean] } else { [w - x, w - x + lean] }
}

fn draw(pal: Palette, ui: &Ui, d: PageTurnData) -> Vec<El> {
    let (room, forward, past) = (d.room, d.forward, d.past);
    let (w, h) = (room[0], room[1]);
    let ends = if forward { -4000.0 } else { 4000.0 };
    // What's behind the front is the page picked's, and what's before it the page left's. Any color erases.
    let side = move |x: [f32; 2], to: f32| {
        let at = |y: f32| x[0] + (x[1] - x[0]) * y / h;
        let (top, foot) = (-PAST, h + 4.0 * PAST);
        vec![[at(top) + PAST, 0.0], [to, 0.0], [to, foot + PAST], [at(foot) + PAST, foot + PAST]]
    };
    let mask = |ends: f32| {
        let mask = d.canvas(ui, move |_, at, shape| shape.fill(side(front(at, room, forward), ends), pal.black));
        mask.pin(Some(-PAST), Some(-PAST), Some(-PAST), Some(-PAST)).blend_mode(BlendMode::DstOut).paint_order(3).inert()
    };
    let (old, new) = (mask(ends).key("wiped-off"), mask(-ends).key("not-yet"));
    let band = el().key("slash").pin(Some(-past), Some(-OVER), Some(-past), None).h(h + OVER).clip_rounded(0.0).inert().paint_order(4);
    let drawn = d.canvas(ui, move |_, at, shape| slash(pal, front(at, room, forward), h, past, forward, shape));
    let band = band.child(drawn.size(w + 2.0 * past, h).absolute(0.0, OVER).instant_changes());
    vec![d.new.layer_isolated(true).child(new), d.old.layer_isolated(true).paint_order(1).child(old), band]
}

/// The band behind its front `x`: an off-white edge, the red, off-white again and its black shadow.
fn slash(pal: Palette, x: [f32; 2], h: f32, past: f32, forward: bool, shape: Shape) -> Shape {
    let way = if forward { -1.0 } else { 1.0 };
    let colors = [pal.paper, pal.primary, pal.paper, pal.black];
    let mut at = [x[0] + past, x[1] + past];
    BAND.iter().zip(colors).fold(shape, |shape, (wide, color)| {
        let next = [at[0] + way * wide[0], at[1] + way * wide[1]];
        // On past the page's top and foot.
        let on = |a: f32, b: f32, y: f32| [a + (b - a) * y / h, y];
        let back = [next[0] + way * 0.5, next[1] + way * 0.5];
        let piece = vec![on(at[0], at[1], -OVER), on(back[0], back[1], -OVER), on(back[0], back[1], h), on(at[0], at[1], h)];
        at = next;
        shape.fill(piece, color)
    })
}
