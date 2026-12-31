//! The chips ☀ ☾ ◐: a small moon of the look it stands for, its sign in that look's ink, in a cream ring. In use, it has a
//! lemon star in front of its corner.

use rune::{BlendMode, Color, El, LineCap, Shape, canvas_with, el, icon};

use kit::wiring::Flags;
use kit::{ButtonData, HalfPicture, Icon, Spring, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::palette::{CREAM, LEMON, LEMON_GLOW, SMOKE};
use super::shapes::{Outline, circle, halo, star};

const BLOOM: Spring = Spring { omega: 17.0, zeta: 0.55 };
const SIGN: f32 = 13.0;
/// The moon's radius.
const MOON: f32 = 9.6;

pub fn chip(ui: &Ui, b: &ButtonData, picture: &HalfPicture) -> El {
    let (key, in_use) = (b.key, b.selected);
    let a = amounts(ui, key, Flags { pressed: b.flags.pressed && !in_use, ..b.flags });
    let to = f32::from(u8::from(in_use));
    let bloom = if ui.reduced_motion() { to } else { ui.spring(key, "bloom", to, BLOOM).max(0.0) };
    let (side, over) = (picture.side, a.over.min(1.0));
    let (light, dark) = (picture.pages[0], *picture.pages.last().expect("a half's page"));
    let inks = [picture.texts[0], *picture.texts.last().expect("a half's text")];
    let both = picture.glyph == Icon::Both;
    let drawing = canvas_with(move |[w, h], _| {
        let at = [w / 2.0, h / 2.0];
        let glow = 0.7 * over * (1.0 - bloom.min(1.0));
        let mut shape = halo(Shape::new(), &circle(at[0], at[1], MOON + 1.6), 6.0, Color::srgb(LEMON_GLOW), glow);
        let ring = Color::srgb(CREAM).mix(Color::srgb(LEMON), over);
        shape = shape.fill(circle(at[0], at[1], MOON + 1.6), Color::srgb(SMOKE));
        shape = shape.stroke_with(circle(at[0], at[1], MOON + 0.4), true, 1.7, LineCap::Round, ring);
        shape = shape.fill(half(at, MOON, 1.0), dark).fill(half(at, MOON, -1.0), light);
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
    let content = el().size(side, side).child(badged(content, bloom));
    let content = content.scale(swollen + (0.9 - swollen) * a.held).opacity(1.0 - 0.55 * a.off).instant_changes();
    el().size(side, side).radius(side / 2.0).focus_ring(2.0, 4.0, ui.tokens().c.border_focus).child(content)
}

/// How much of what a star lies in front of is cut away round it.
const APART: f32 = 1.7;

/// `disc` and a lemon star of radius `r` in front of it at `at`, by the disc's size, `k` of the way there. What's behind the disc shows between
/// the two, so the star is told from a white one as well as from a black one. Both are as large as what they're pinned in.
pub fn starred(disc: El, at: fn([f32; 2]) -> [f32; 2], r: f32, k: f32) -> El {
    let all = Some(0.0);
    let whole = el().pin(all, all, all, all);
    if k <= 0.02 {
        return whole.child(disc);
    }
    let shape = |r: f32, color: Color| {
        behind(canvas_with(move |size, _| Shape::new().fill(star(at(size), r, 0.2 + 1.6 * (1.0 - k)), color))).paint_order(1)
    };
    // A layer of its own, so what's cut away is only the disc.
    let cut = shape(r * k + APART * k.min(1.0), Color::WHITE).blend_mode(BlendMode::DstOut);
    whole.child(el().pin(all, all, all, all).layer_isolated(true).child(disc).child(cut)).child(shape(r * k, Color::srgb(LEMON)))
}

/// [`starred`] over the lower right corner of what's round, where Phantom's check is.
pub fn badged(disc: El, k: f32) -> El {
    starred(disc, |[w, h]| [w - 3.6, h - 3.6], 6.5, k)
}

/// Half a moon: its right one, or its left where `way` is -1. The left one goes a little under the right, so no seam shows.
fn half([x, y]: [f32; 2], r: f32, way: f32) -> Outline {
    use std::f32::consts::PI;
    let under = if way < 0.0 { 0.4 } else { 0.0 };
    (0..=16).map(|i| -PI / 2.0 + PI * i as f32 / 16.0).map(|a| [x + under + way * a.cos() * r, y + a.sin() * r]).collect()
}
