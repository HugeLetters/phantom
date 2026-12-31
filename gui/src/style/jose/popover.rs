//! The notices' popover, whose tail joins it to the notice in the status bar, and the color picker, which has none. It's the
//! menus' glass, and the comet is its rim: it leaves the notice, runs up the plate's left side and along its top, and stops
//! at its corner as a star. The rest of the rim is as thin as a menu's.

use rune::{Color, El, Shape, canvas_with, el};

use kit::{BackdropData, Ui};

use super::backdrop::behind;
use super::comet::{curve, head, lasts, part_of, ribbon, size};
use super::floats::{At, Coming, Pose};
use super::menu::{CORNER, glass, shadow};
use super::palette::{LEMON, LEMON_GLOW, SMOKE};
use super::shapes::{Outline, ease, inflate};

/// How long the comet flies.
const FLIGHT: f32 = 0.28;
/// How far the panel stands over the bar ([`kit::style::Spacing::tail`]).
pub const TAIL: f32 = 13.0;
/// How far the tail's tip is under the panel: the middle of the notice's sign.
const DOWN: f32 = TAIL + 9.0;
/// The smoke in the glass behind the words, a menu's.
const SMOKED: f32 = 0.6;
/// The thin rim, a menu's.
const RIM: f32 = 1.5;
/// The star at rest.
const STAR: f32 = 11.0;

pub fn popover(ui: &Ui, d: &BackdropData, mut panel: El, at: Option<f32>) -> El {
    // The plate and the words come with the comet.
    let coming = Coming::new(ui, d, lasts(FLIGHT), |secs| Pose { shows: ease(0.03, 0.18, secs), ..Pose::REST });
    for part in &mut panel.children {
        let was = std::mem::replace(part, el());
        *part = coming.carried(was);
    }
    let plate = Coming::new(ui, d, lasts(FLIGHT), |secs| Pose { shows: ease(0.0, 0.1, secs), ..Pose::REST });
    let glass = glass(ui, 2600).child(behind(el().fill(Color::srgb(SMOKE).alpha(SMOKED))));
    let back = canvas_with(|[w, h], _| shadow(w, h)).blur(12.0);
    let panel = panel
        .child(plate.carried(behind(back)).paint_order(-4))
        .child(plate.carried(behind(glass)).paint_order(-3))
        .child(coming.drawn(ui, false, move |size, _, when, shape| rim(size, when, at.map(|x| x - 2.0), shape)));
    // In a box of its own, whose opacity is its leaving's.
    if d.gone > 0.0 { rune::col().shrink().min_h(0.0).child(panel).opacity((1.0 - d.gone).max(0.001)).instant_changes() } else { panel }
}

/// The quarter of a circle about (`x`, `y`), from `from` quarters round, as the glass's corners are cut.
fn corner([x, y]: [f32; 2], from: f32) -> impl Iterator<Item = [f32; 2]> {
    (1..=8).map(move |k| (from + k as f32 / 8.0) * std::f32::consts::FRAC_PI_2).map(move |a| [x + a.cos() * CORNER, y + a.sin() * CORNER])
}

/// The plate's outline and the comet on it. `foot` is how far in the tail's tip is.
fn rim([w, h]: [f32; 2], at: At, foot: Option<f32>, mut shape: Shape) -> Shape {
    let flown = at.along(0.0, FLIGHT);
    let top_left = [CORNER, CORNER];
    // The comet's way, which is the outline itself. With a tail, the tail takes the bottom left corner's place.
    let mut way = match foot {
        Some(x) => {
            let tip = [x, h + DOWN];
            let mut way = vec![tip];
            way.extend(curve(tip, [x - 4.0, h + 0.4 * DOWN], [0.0, h + 4.0], [0.0, h - 16.0], 14));
            way
        }
        None => {
            let mut way = vec![[(0.4 * w).min(120.0), h], [CORNER, h]];
            way.extend(corner([CORNER, h - CORNER], 1.0));
            way
        }
    };
    way.push([0.0, CORNER]);
    way.extend(corner(top_left, 2.0));
    way.push([w - CORNER, 0.0]);
    way.extend(corner([w - CORNER, CORNER], 3.0).take(4));
    // The rest of the outline, on from the comet's end and back to its start.
    let mut rest: Outline = vec![*way.last().expect("it has a way")];
    rest.extend(corner([w - CORNER, CORNER], 3.0).skip(4));
    rest.push([w, h - CORNER]);
    rest.extend(corner([w - CORNER, h - CORNER], 0.0));
    match foot {
        Some(x) => {
            let mouth = [x + 22.0, h];
            rest.push(mouth);
            let down: Vec<_> = curve(mouth, [x + 9.0, h + 1.0], [x + 3.0, h + 0.35 * DOWN], way[0], 14).collect();
            rest.extend(down);
            // The tail's own glass: under the plate's foot, and round the corner the glass has and the tail covers.
            let mut tail = vec![[CORNER, h]];
            tail.extend(corner([CORNER, h - CORNER], 1.0));
            tail.push([0.0, h - 16.0]);
            tail.extend(way.iter().take(15).rev().skip(1).copied());
            tail.extend(curve(way[0], [x + 3.0, h + 0.35 * DOWN], [x + 9.0, h + 1.0], mouth, 14));
            shape = shape.fill(tail, Color::srgb(SMOKE).alpha(0.9 * at.along(0.0, 0.1)));
        }
        None => rest.push(way[0]),
    }
    let shown = at.along(0.1, 0.16);
    let edge: Outline = way.iter().chain(&rest).copied().collect();
    for k in 1..=3 {
        let mut out = inflate(&edge, 1.4 * k as f32);
        out.push(out[0]);
        shape = shape.stroke(out, 1.6, Color::srgb(LEMON_GLOW).alpha(0.3 * shown / k as f32));
    }
    shape = shape.stroke(rest, RIM, Color::srgb(LEMON).alpha(shown));
    let flown_way = part_of(&way, flown);
    let tip = flown_way.last().copied().unwrap_or(way[0]);
    // As thin as the rim where it starts, and wide enough to hide the edge and the corners under it.
    let wide = |k: f32| RIM + 8.5 * k.powf(0.7);
    if flown_way.len() > 2 {
        for more in [9.0, 5.5, 2.5] {
            shape = shape.fill(ribbon(&flown_way, |k| wide(k) + more * k), Color::srgb(LEMON_GLOW).alpha(0.1));
        }
        shape = shape.fill(ribbon(&flown_way, wide), Color::srgb(LEMON));
    }
    let grown = size(at.secs, FLIGHT);
    head(shape, tip, STAR * grown, 5.0 * (1.0 - flown))
}
