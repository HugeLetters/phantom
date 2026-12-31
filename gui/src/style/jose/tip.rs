//! A tooltip: its words on a near-black plate, so that they read over the lemon strip, a flag and a bright moon alike, while
//! a comet flies under them, turns up round the plate's end and stops as a star.
//! The star rests near enough to the plate's end to stay in the window where a tooltip lies against its right edge.

use rune::{Color, El, Shape};

use kit::{BackdropData, Ui};

use super::comet::{curve, head, lasts, part_of, ribbon, size};
use super::floats::{At, Coming, Pose};
use super::palette::{CYAN, LEMON, SMOKE};
use super::shapes::{circle, ease, moved};

/// How long the comet flies.
const FLIGHT: f32 = 0.26;
/// How opaque the plate is.
const PLATE: f32 = 0.98;
/// How far past its box a plate may go: Rune keeps 12 points of the window free round it.
const PAST: f32 = 11.0;
/// How far past the plate's end the star rests.
const BEYOND: f32 = 2.0;

pub fn tip(ui: &Ui, d: &BackdropData, mut el: El) -> El {
    // The words come once the plate is out under them.
    let coming = Coming::new(ui, d, lasts(FLIGHT), |secs| Pose { shows: ease(0.14, 0.24, secs), ..Pose::REST });
    for part in &mut el.children {
        let was = std::mem::replace(part, rune::el());
        *part = coming.carried(was);
    }
    let el = el.child(coming.drawn(ui, false, |size, _, at, shape| comet(size, at, shape)));
    // It leaves whole: the words are never without their plate.
    if d.gone > 0.0 { el.opacity((1.0 - d.gone).max(0.001)) } else { el }
}

/// The plate and the comet round it.
fn comet([w, h]: [f32; 2], at: At, mut shape: Shape) -> Shape {
    let flown = at.along(0.0, FLIGHT);
    let lean = (h * 0.16).min(7.0);
    // The plate comes out behind the comet.
    let long = ((w + 2.0 * lean + 40.0) * flown - 30.0).clamp(0.0, w + 5.0);
    if long > 1.0 {
        let plate = vec![[lean - 5.0, -1.0], [long + lean, -2.0], [long - lean, h + 1.0], [-lean - 3.0, h + 2.0]];
        shape = shape.fill(moved(&plate, 2.0, 4.0), Color::BLACK.alpha(0.45)).fill(plate, Color::srgb(SMOKE).alpha(PLATE));
    }
    // Under the words and up round the plate's end.
    let turn = [w + 1.0, h + 1.0];
    let end = [w + BEYOND, (h * 0.18).min(8.0) - 2.0];
    let mut way = vec![[-PAST, h + 6.0]];
    way.extend(curve(way[0], [w * 0.3, h + 0.5], [w * 0.7, h + 3.0], turn, 22));
    way.extend(curve(turn, [w + 8.0, h - 1.0], [w + 9.0, h * 0.5], end, 10));
    let flown_way = part_of(&way, flown);
    let tip = flown_way.last().copied().unwrap_or(way[0]);
    let tail = |k: f32| 1.2 + 4.8 * k.powf(1.2) * flown;
    if flown_way.len() > 2 {
        let cyan: Vec<_> = flown_way.iter().map(|[x, y]| [*x - 1.0, *y + 3.6]).collect();
        shape = shape
            .fill(ribbon(&flown_way, |k| tail(k) + 5.0 + 6.0 * k), Color::srgb(SMOKE).alpha(0.9))
            .fill(ribbon(&cyan, |k| 0.6 + 1.2 * k), Color::srgb(CYAN).alpha(0.8))
            .fill(ribbon(&flown_way, tail), Color::srgb(LEMON));
    }
    // The star turns as it flies, and rests upright.
    let grown = size(at.secs, FLIGHT) * (1.0 - at.gone);
    let [x, y] = tip;
    let spin = 5.0 * (1.0 - flown);
    let shape = if grown > 0.01 { shape.fill(circle(x, y, 9.0 * grown), Color::srgb(SMOKE).alpha(0.9)) } else { shape };
    head(shape, [x, y], 7.5 * grown, spin)
}
