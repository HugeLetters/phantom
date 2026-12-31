//! The chips ☀ ☾ ◐: a small moon of the look it stands for, its sign in that look's ink, in a cream ring. In use it's told by its shape: a thin
//! crescent holds it, a star at its open side, or a flower's outline is round it.

use rune::{Color, El, LineCap, Path, Shape, canvas_with, el, icon};

use kit::wiring::Flags;
use kit::{HalfPicture, Icon, Spring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::options;
use super::palette::{CREAM, LEMON, LEMON_GLOW, SMOKE};
use super::shapes::{Outline, circle, halo, star};

const BLOOM: Spring = Spring { omega: 17.0, zeta: 0.55 };
const SIGN: f32 = 13.0;
/// The moon's radius.
const MOON: f32 = 9.6;

pub fn chip(ui: &Ui, key: &str, in_use: bool, f: Flags, picture: &HalfPicture) -> El {
    let a = amounts(ui, key, Flags { pressed: f.pressed && !in_use, ..f });
    let to = f32::from(u8::from(in_use));
    let bloom = if ui.reduced_motion() { to } else { ui.spring(key, "bloom", to, BLOOM).max(0.0) };
    let (side, over) = (picture.side, a.over.min(1.0));
    let (light, dark) = (picture.pages[0], *picture.pages.last().expect("a half's page"));
    let inks = [picture.texts[0], *picture.texts.last().expect("a half's text")];
    let both = picture.glyph == Icon::Both;
    let which = options::chips();
    let drawing = canvas_with(move |[w, h], _| {
        let at = [w / 2.0, h / 2.0];
        let moon = MOON;
        let glow = 0.7 * over * (1.0 - bloom.min(1.0));
        let shape = halo(Shape::new(), &circle(at[0], at[1], moon + 1.6), 6.0, Color::srgb(LEMON_GLOW), glow);
        let mut shape = mark(shape, which, at, moon + 2.0, bloom);
        let ring = Color::srgb(CREAM).mix(Color::srgb(LEMON), over);
        shape = shape.fill(circle(at[0], at[1], moon + 1.6), Color::srgb(SMOKE));
        shape = shape.stroke_with(circle(at[0], at[1], moon + 0.4), true, 1.7, LineCap::Round, ring);
        shape = shape.fill(half(at, moon, 1.0), dark).fill(half(at, moon, -1.0), light);
        if both {
            // Its left half filled, its right one drawn round, each in its own look's ink.
            let right: Outline = half(at, 4.6, 1.0);
            shape = shape.fill(half(at, 5.2, -1.0), inks[0]).stroke_with(right, true, 1.3, LineCap::Round, inks[1]);
        }
        shape
    });
    let sign = (!both).then(|| icon(ui.icon(picture.glyph), SIGN).color(inks[0]).absolute((side - SIGN) / 2.0, (side - SIGN) / 2.0));
    let swollen = 1.0 + if in_use { 0.04 } else { 0.12 } * a.over;
    let content = el().size(side, side).child(behind(drawing)).children(sign);
    let content = content.scale(swollen + (0.9 - swollen) * a.held).opacity(1.0 - 0.55 * a.off).instant_changes();
    el().size(side, side).radius(side / 2.0).focus_ring(2.0, 4.0, ui.tokens().c.border_focus).child(content)
}

/// Half a moon: its right one, or its left where `way` is -1. The left one goes a little under the right, so no seam shows.
fn half([x, y]: [f32; 2], r: f32, way: f32) -> Outline {
    use std::f32::consts::PI;
    let under = if way < 0.0 { 0.4 } else { 0.0 };
    (0..=16).map(|i| -PI / 2.0 + PI * i as f32 / 16.0).map(|a| [x + under + way * a.cos() * r, y + a.sin() * r]).collect()
}

/// What says that what's at `at`, `r` in radius, is in use: `k` of the way there, a touch past 1 as it comes.
pub fn mark(shape: Shape, which: u8, at: [f32; 2], r: f32, k: f32) -> Shape {
    if k <= 0.02 {
        return shape;
    }
    if which == 1 { held(shape, at, r, k) } else { flower(shape, at, r, k) }
}

/// A crescent round its lower left, that turns into its place, and a star between its horns.
fn held(shape: Shape, [x, y]: [f32; 2], r: f32, k: f32) -> Shape {
    const BENDS: usize = 36;
    /// Where it's thickest, and how far round it goes to each side of that, in radians.
    const MIDDLE: f32 = 2.36;
    const ROUND: f32 = 2.2;
    let (near, lemon) = (k.min(1.0), Color::srgb(LEMON));
    let turn = MIDDLE - 1.3 * (1.0 - k);
    let place = |i: usize, thick: f32| {
        let u = 2.0 * i as f32 / BENDS as f32 - 1.0;
        let a = turn + u * ROUND;
        let far = r + 1.0 + thick * (1.0 - u * u).powf(0.8) * near;
        [x + a.cos() * far, y + a.sin() * far]
    };
    let moon: Outline = (0..=BENDS).map(|i| place(i, 3.0)).chain((0..=BENDS).rev().map(|i| place(i, 0.0))).collect();
    let moon = Path::new().polygon(moon);
    let a = turn - std::f32::consts::PI;
    let at = [x + a.cos() * (r + 1.4), y + a.sin() * (r + 1.4)];
    shape.fill_path(&moon, lemon).fill(star(at, 4.0 * k, 0.3 + 2.0 * (1.0 - k)), lemon)
}

/// The outline of a flower, opening.
fn flower(shape: Shape, [x, y]: [f32; 2], r: f32, k: f32) -> Shape {
    const BENDS: usize = 96;
    let round: Outline = (0..BENDS)
        .map(|i| i as f32 * std::f32::consts::TAU / BENDS as f32)
        .map(|a| {
            let far = r + (0.6 + 2.2 * (4.0 * a).cos().abs().powf(0.7)) * k;
            [x + a.cos() * far, y + a.sin() * far]
        })
        .collect();
    let near = k.min(1.0);
    shape.fill(round.clone(), Color::srgb(SMOKE).alpha(near)).fill(round.clone(), Color::srgb(LEMON).alpha(0.16 * near)).stroke_with(
        round,
        true,
        1.25,
        LineCap::Round,
        Color::srgb(LEMON).alpha(near),
    )
}
