//! The shop's switch and checkbox. What it's set to shows in its shape and its place, never in its color alone. At rest nothing in one
//! moves; under the pointer it swells and glows, a press sinks it, off it's faint.

use std::f32::consts::TAU;

use rune::{Color, El, LineCap, Shape, ShapeGradient, canvas_with, el, row, text};

use kit::blocks::Toggle;
use kit::wiring::{Attach, Flags};
use kit::{Spring, ToggleData, ToggleKind, ToggleWiring, Ui};

use super::backdrop::behind;
use super::button::{Amounts, amounts};
use super::fonts::face;
use super::options;
use super::palette::{CREAM, INK, LEMON, LEMON_GLOW, NAVY, PALE_LEMON, PLATE, SHEEN, SMOKE, TAPE};
use super::shapes::{Outline, circle, ease, halo, moved, phase, rounded, star, turned};

/// Going on it lands a little past its place, as a chosen row's flag does; going off it doesn't.
const ON: Spring = Spring { omega: 15.0, zeta: 0.6 };
const OFF: Spring = Spring { omega: 18.0, zeta: 1.0 };

/// The kit keeps a switch 44 points; what's past that is glow.
const SWITCH: [f32; 2] = [46.0, 24.0];
const SIGN: [f32; 2] = [46.0, 32.0];
const BOX: f32 = 22.0;

/// The toggle's slot. Every case is drawn here; its parent's is kept for none.
pub fn toggle(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring, _: &Toggle) -> El {
    match t.kind {
        ToggleKind::Switch => switch(ui, options::switch(), t.key, t.checked, t.flags),
        ToggleKind::Checkbox => {
            let line = checkbox(ui, options::checkbox(), t.key, t.label, t.checked, t.flags);
            wiring.attach_with(line, Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
        }
    }
}

fn set(ui: &Ui, key: &str, on: bool) -> f32 {
    let to = f32::from(u8::from(on));
    if ui.reduced_motion() { to } else { ui.spring(key, "set", to, if on { ON } else { OFF }) }
}

/// The pose every one of them has: swollen under the pointer, sunk while it's held, faint while it's off.
fn posed(a: Amounts, el: El) -> El {
    let swollen = 1.0 + 0.07 * a.over;
    el.scale(swollen + (0.92 - swollen) * a.held).opacity(1.0 - 0.58 * a.off).instant_changes()
}

pub fn switch(ui: &Ui, which: u8, key: &str, on: bool, f: Flags) -> El {
    let (a, set) = (amounts(ui, key, f), set(ui, key, on));
    let [w, h] = if which == 3 { SIGN } else { SWITCH };
    let drawing = canvas_with(move |[w, h], _| match which {
        1 => waxing(a, set, [w, h]),
        2 => comet(a, set, [w, h]),
        _ => sign(a, set, [w, h]),
    });
    let content = el().size(w, h).child(behind(drawing));
    let content = if which == 3 { content.child(word(set)) } else { content };
    el().size(w, h).radius(h / 2.0).focus_ring(2.0, 2.5, ui.tokens().c.border_focus).child(posed(a, content))
}

fn between(from: f32, to: f32, at: f32) -> f32 {
    from + (to - from) * at
}

/// A thin moon at the left of a dark track; on, it has crossed to the right and is full, wider than its track, and the stars it passed are out.
fn waxing(a: Amounts, on: f32, [w, h]: [f32; 2]) -> Shape {
    let [lemon, pale, smoke] = [LEMON, PALE_LEMON, SMOKE].map(Color::srgb);
    let (k, y) = (on.clamp(0.0, 1.0), h / 2.0);
    let track = moved(&rounded(w - 3.0, 17.0, 8.5), 1.5, y - 8.5);
    let mut shape = halo(Shape::new(), &track, 7.0, Color::srgb(LEMON_GLOW), 0.34 * k + 0.4 * a.over.min(1.0));
    shape = shape.fill(track.clone(), Color::srgb(NAVY).mix(smoke, 1.0 - 0.7 * k));
    shape = shape.stroke_with(track, true, 1.4, LineCap::Round, pale.alpha(between(0.6, 1.0, k.max(a.over.min(1.0)))));
    for (i, (x, far, r)) in [(9.0, 0.35, 3.1), (17.5, 0.6, 2.4), (25.0, 0.85, 3.3)].into_iter().enumerate() {
        let out = ease(far - 0.3, far, k);
        let up = [1.6, -2.6, 1.2][i];
        if out > 0.01 {
            shape = shape.fill(star([x, y + up], r * out, 0.3 * i as f32), lemon);
        }
    }
    let x = between(11.0, w - 12.5, on);
    let r = between(7.2, 11.0, k) + a.over;
    shape = shape.fill(circle(x, y, r + 1.6), smoke);
    if k < 0.98 {
        shape = shape.stroke_with(circle(x, y, r - 0.6), true, 1.1, LineCap::Round, pale.alpha(0.55 * (1.0 - k)));
    }
    shape = halo(shape, &circle(x, y, r), 4.0, Color::srgb(LEMON_GLOW), 0.5 * k);
    shape = moon(shape, [x, y], r, between(0.24, 1.0, k), lemon);
    // Its craters, once it's full enough to show them.
    let seas = ease(0.6, 1.0, k);
    [(-3.4, -3.0, 2.5), (3.6, 1.2, 1.9), (-1.6, 4.6, 1.5)].into_iter().fold(shape, |shape, (dx, dy, size)| {
        if seas < 0.02 { shape } else { shape.fill(circle(x + dx, y + dy, size * seas), Color::srgb(0xe3c91a)) }
    })
}

fn moon(shape: Shape, at: [f32; 2], r: f32, lit: f32, color: Color) -> Shape {
    if lit > 0.995 {
        return shape.fill(circle(at[0], at[1], r), color);
    }
    phase(at, r, lit).into_iter().fold(shape, |shape, slice| shape.fill(slice, color))
}

/// The comet's way: a shallow arc, as the sky's comets fall.
fn way(x: f32, [w, h]: [f32; 2]) -> f32 {
    let u = (x / w).clamp(0.0, 1.0);
    h * 0.36 + h * 0.3 * u * u
}

/// A hollow star at the start of a dotted way, a hoop at its end; on, it has shot into the hoop and is lit, its tail along the whole way.
fn comet(a: Amounts, on: f32, [w, h]: [f32; 2]) -> Shape {
    let [lemon, pale, smoke] = [LEMON, PALE_LEMON, SMOKE].map(Color::srgb);
    let k = on.clamp(0.0, 1.0);
    let (start, end) = (9.0, w - 10.0);
    let x = between(start, end, on);
    let y = way(x, [w, h]);
    let mut shape = Shape::new();
    let rest = 1.0 - k;
    for i in 0..3 {
        let x = 20.5 + 4.6 * i as f32;
        shape = shape.fill(circle(x, way(x, [w, h]), 1.05), pale.alpha(0.85 * rest));
    }
    if rest > 0.01 {
        let hoop = circle(end, way(end, [w, h]), 5.6);
        shape = shape.stroke_with(hoop, true, 1.3, LineCap::Round, pale.alpha(0.75 * rest));
    }
    // The tail: thin where it began, as thick as the star's middle at the star.
    let long = ((x - start) * 1.3).max(0.0);
    if long > 3.0 {
        const BENDS: usize = 8;
        let tail = |thick: f32| -> Outline {
            let at = |i: usize| x - long + long * i as f32 / BENDS as f32;
            let side = |i: usize, way_out: f32| {
                let x = at(i);
                [x, way(x, [w, h]) + way_out * thick * (i as f32 / BENDS as f32).powf(0.75)]
            };
            (0..=BENDS).map(|i| side(i, -1.0)).chain((0..=BENDS).rev().map(|i| side(i, 1.0))).collect()
        };
        let along = |color: Color, from: f32| ShapeGradient::linear([x - long, 0.0], [x, 0.0], [(0.0, color.alpha(from)), (1.0, color)]);
        shape = shape
            .fill_gradient(tail(9.0 + 1.5 * a.over), along(Color::srgb(LEMON_GLOW).alpha(0.4), 0.0))
            .fill_gradient(tail(6.2), along(lemon, 0.25))
            .fill_gradient(tail(2.2), along(Color::srgb(SHEEN), 0.0));
    }
    let r = between(8.2, 11.6, k) + a.over;
    let turn = 0.2 + on * TAU * 0.4 + 0.25 * a.over;
    let head = star([x, y], r, turn);
    shape = halo(shape, &head, 6.0, Color::srgb(LEMON_GLOW), 0.55 * k + 0.35 * a.over.min(1.0));
    shape = shape.fill(super::shapes::inflate(&head, 1.2), smoke);
    shape = shape.fill(head.clone(), smoke.mix(lemon, k));
    if rest > 0.01 { shape.stroke_with(head, true, 1.5, LineCap::Round, pale.alpha(rest)) } else { shape }
}

/// Where the sign hangs from, and its board: its middle under that and its size.
const NAIL: [f32; 2] = [23.0, 3.0];
const BOARD: [f32; 3] = [21.0, 44.0, 18.0];

/// How the board stands: how much of its height shows as it turns over, whether that's the lit side, and how far askew it hangs.
fn hangs(on: f32) -> (f32, bool, f32) {
    let k = on.clamp(0.0, 1.0);
    let over = (std::f32::consts::PI * k).cos();
    (over.abs().max(0.04), k >= 0.5, 0.15 * (1.0 - on))
}

/// The shop's sign on its two cords: turned over it's lemon and hangs straight; else it's dark, and hangs askew.
fn sign(a: Amounts, on: f32, _: [f32; 2]) -> Shape {
    let (tall, lit, askew) = hangs(on);
    let [mid, w, h] = BOARD;
    let [nx, _] = NAIL;
    let k = on.clamp(0.0, 1.0);
    let place = |points: &[[f32; 2]]| {
        let flat: Outline = points.iter().map(|[x, y]| [nx + x, mid + y * tall]).collect();
        turned(&flat, askew, NAIL)
    };
    let board = place(&moved(&rounded(w, h, 2.5), -w / 2.0, -h / 2.0));
    let cords = place(&[[-w / 2.0 + 5.0, -h / 2.0 + 1.0], [w / 2.0 - 5.0, -h / 2.0 + 1.0]]);
    let pale = Color::srgb(PALE_LEMON);
    let mut shape = cords.iter().fold(Shape::new(), |shape, at| shape.line(NAIL, *at, 1.1, LineCap::Round, pale.alpha(0.9)));
    shape = halo(shape, &board, 6.0, Color::srgb(LEMON_GLOW), 0.5 * k + 0.4 * a.over.min(1.0));
    shape = if lit {
        let under = place(&moved(&rounded(w, h, 2.0), -w / 2.0 + 1.5, -h / 2.0 + 2.2));
        shape.fill(under, Color::srgb(TAPE)).fill(board, Color::srgb(LEMON))
    } else {
        shape.fill(board.clone(), Color::srgb(PLATE)).stroke_with(board, true, 1.4, LineCap::Round, pale.alpha(0.8))
    };
    shape.fill(star(NAIL, 3.6, 0.0), Color::srgb(LEMON))
}

/// What the sign says, as its board stands.
fn word(on: f32) -> El {
    let (tall, lit, askew) = hangs(on);
    let (says, ink) = if lit { ("ON", INK) } else { ("OFF", CREAM) };
    let middle = [NAIL[0], BOARD[0]];
    let to = turned(&[middle], askew, NAIL)[0];
    let (sin, cos) = askew.sin_cos();
    let says = text(says.to_owned()).font(face(13.5)).color(Color::srgb(ink));
    let [w, h] = SIGN;
    let pose = [cos, sin, -sin * tall, cos * tall, to[0] - w / 2.0, to[1] - h / 2.0];
    row().size(w, h).center().transform_matrix(pose).child(says).absolute(0.0, 0.0).inert()
}

pub fn checkbox(ui: &Ui, which: u8, key: &str, label: &str, on: bool, f: Flags) -> El {
    let (a, set) = (amounts(ui, key, f), set(ui, key, on));
    let drawing = canvas_with(move |size, _| if which == 1 { stuck(a, set, size) } else { ringed(a, set, size) });
    let square = el().size(BOX, BOX).radius(if which == 1 { 4.0 } else { BOX / 2.0 });
    let square = square.focus_ring(2.0, 2.0, ui.tokens().c.border_focus);
    let square = square.child(posed(a, el().size(BOX, BOX).child(behind(drawing))));
    let ink = Color::srgb(CREAM).mix(Color::srgb(LEMON), a.over.min(1.0));
    let words = text(label.to_owned()).font(face(14.0)).color(ink.alpha(1.0 - 0.5 * a.off));
    row().gap(9.0).center_y().child(square).child(words)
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
        shape = shape.fill(super::shapes::inflate(&stuck, 1.3), Color::srgb(SMOKE)).fill(stuck, Color::srgb(LEMON));
        shape = ticked(shape, [w, h + 1.0], ease(0.5, 1.0, k), 0.92);
    }
    shape
}

/// An empty ring; ticked, a full moon has waxed in it, a tick on the moon.
fn ringed(a: Amounts, on: f32, [w, h]: [f32; 2]) -> Shape {
    let (k, over) = (on.clamp(0.0, 1.0), a.over.min(1.0));
    let ring = circle(w / 2.0, h / 2.0, 9.4);
    let mut shape = halo(Shape::new(), &ring, 5.0, Color::srgb(LEMON_GLOW), 0.6 * over.max(0.7 * k));
    shape = shape.fill(ring.clone(), Color::srgb(SMOKE).alpha(0.85));
    if k > 0.01 {
        shape = moon(shape, [w / 2.0, h / 2.0], 9.4, k, Color::srgb(LEMON));
    }
    shape = shape.stroke_with(ring, true, 1.8, LineCap::Round, Color::srgb(CREAM).mix(Color::srgb(LEMON), over.max(k)));
    ticked(shape, [w, h], ease(0.55, 1.0, k), 1.05)
}
