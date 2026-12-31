//! The shop's checkbox: a cream-rimmed box; ticked, a star sticker with a tick is stuck on it, larger than the box. Its words wrap where
//! the line is short.

use rune::{Color, El, LineCap, Shape, canvas_with, el, row, text};

use kit::wiring::Flags;
use kit::{Spring, Ui};

use super::backdrop::behind;
use super::button::{Amounts, amounts};
use super::fonts::face;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, SMOKE};
use super::shapes::{ease, halo, inflate, moved, rounded, star, turned};
use super::toggle::{posed, set};

/// Going on the star lands a little past its size, as a chosen row's flag does its place; going off it doesn't.
const ON: Spring = Spring { omega: 15.0, zeta: 0.6 };
const OFF: Spring = Spring { omega: 18.0, zeta: 1.0 };
const BOX: f32 = 22.0;

/// The box and its words.
pub fn checkbox(ui: &Ui, key: &str, label: &str, on: bool, f: Flags) -> El {
    let a = amounts(ui, key, f);
    let stuck_on = set(ui, key, "set", on, if on { ON } else { OFF });
    let drawing = canvas_with(move |size, _| stuck(a, stuck_on, size));
    let square = el().size(BOX, BOX).radius(4.0).focus_ring(2.0, 2.0, ui.tokens().c.border_focus);
    let square = square.child(posed(a, el().size(BOX, BOX).child(behind(drawing))));
    let ink = Color::srgb(CREAM).mix(Color::srgb(LEMON), a.over.min(1.0));
    let words = text(label.to_owned()).font(face(14.0)).color(ink.alpha(1.0 - 0.5 * a.off));
    row().gap(9.0).center_y().child(square).child(words.shrink())
}

fn between(from: f32, to: f32, at: f32) -> f32 {
    from + (to - from) * at
}

/// A tick in the middle of a `size`d box, as far as `on`.
fn ticked(shape: Shape, [w, h]: [f32; 2], on: f32, k: f32) -> Shape {
    let at = |x: f32, y: f32| [w / 2.0 + x * k, h / 2.0 + y * k];
    let first = on.min(0.4) / 0.4;
    let second = ((on - 0.4) / 0.6).clamp(0.0, 1.0);
    if first <= 0.02 {
        return shape;
    }
    let (a, b, c) = (at(-3.7, 0.4), at(-0.9, 3.1), at(4.0, -2.9));
    let to = |from: [f32; 2], to: [f32; 2], far: f32| [between(from[0], to[0], far), between(from[1], to[1], far)];
    let mut line = vec![a, to(a, b, first)];
    if second > 0.02 {
        line.push(to(b, c, second));
    }
    shape.stroke_with(line, false, 2.5, LineCap::Round, Color::srgb(INK))
}

/// A cream-rimmed box; ticked, a star is stuck on it, larger than the box, a tick on the star.
fn stuck(a: Amounts, on: f32, [w, h]: [f32; 2]) -> Shape {
    let k = on.clamp(0.0, 1.0);
    let frame = turned(&moved(&rounded(w - 6.0, h - 6.0, 2.5), 3.0, 3.0), -0.05, [w / 2.0, h / 2.0]);
    let over = a.over.min(1.0);
    // The box gives way as the star lands: none of it shows between the star's points.
    let left = 1.0 - ease(0.4, 0.9, k);
    let mut shape = halo(Shape::new(), &frame, 5.0, Color::srgb(LEMON_GLOW), 0.6 * over * left);
    shape = shape.fill(frame.clone(), Color::srgb(SMOKE).alpha(0.8 * left));
    shape = shape.stroke_with(frame, true, 2.0, LineCap::Round, Color::srgb(CREAM).mix(Color::srgb(LEMON), over).alpha(left));
    if on > 0.02 {
        let stuck = star([w / 2.0, h / 2.0 + 0.3], 13.2 * on, 0.16 - 1.9 * (1.0 - k));
        shape = halo(shape, &stuck, 5.0, Color::srgb(LEMON_GLOW), 0.5 * k.min(0.4 + over));
        shape = shape.fill(inflate(&stuck, 1.3), Color::srgb(SMOKE)).fill(stuck, Color::srgb(LEMON));
        shape = ticked(shape, [w, h + 1.0], ease(0.5, 1.0, k), 0.92);
    }
    shape
}
