//! A color's swatch: a full moon of that color, flat and whole, in a cream ring. One set by hand has a lemon star at its edge. Under the pointer
//! its ring is lemon and halos; while its picker is open it's marked as a chip in use is. An App icon's picture is the parent's.

use rune::{Color, El, LineCap, Shape, canvas_with, el};

use kit::picture::Picture;
use kit::wiring::Flags;
use kit::{PictureData, Pictured, Swatch, Ui};

use super::backdrop::behind;
use super::button::amounts;
use super::chip::mark;
use super::options;
use super::palette::{CREAM, LEMON, LEMON_GLOW, SMOKE};
use super::shapes::{circle, halo, star};

/// The color's own radius.
const MOON: f32 = 9.4;

pub fn picture(ui: &Ui, d: &PictureData, parent: &Picture) -> El {
    let Pictured::Color(swatch) = d.shows else { return parent(ui, d) };
    let f = Flags { hovered: d.active, pressed: d.pressed, focused: d.focused, ..Flags::default() };
    color(ui, d.key, swatch, d.open, f, d.side.unwrap_or(22.0))
}

pub fn color(ui: &Ui, key: &str, c: Swatch, open: bool, f: Flags, side: f32) -> El {
    let a = amounts(ui, key, f);
    let over = a.over.min(1.0);
    let which = options::chips();
    let drawing = canvas_with(move |[w, h], _| {
        let [x, y] = [w / 2.0, h / 2.0];
        let mut shape = Shape::new();
        if open {
            shape = mark(shape, which, [x, y], MOON + 2.9, 1.0);
        } else {
            shape = halo(shape, &circle(x, y, MOON + 2.2), 6.0, Color::srgb(LEMON_GLOW), 0.75 * over);
        }
        let ring = Color::srgb(CREAM).mix(Color::srgb(LEMON), over);
        shape = shape.fill(circle(x, y, MOON + 2.9), Color::srgb(SMOKE)).fill(circle(x, y, MOON), c.color);
        shape = shape.stroke_with(circle(x, y, MOON + 1.7), true, 1.6, LineCap::Round, ring);
        if c.by_hand {
            let at = [x + 8.4, y + 7.8];
            shape = shape.fill(star(at, 8.0, 0.2), Color::srgb(SMOKE)).fill(star(at, 6.2, 0.2), Color::srgb(LEMON));
        }
        shape
    });
    let swollen = 1.0 + 0.1 * a.over;
    let content = el().size(side, side).child(behind(drawing)).scale(swollen + (0.92 - swollen) * a.held).instant_changes();
    el().size(side, side).radius(side / 2.0).focus_ring(2.0, 4.0, ui.tokens().c.border_focus).child(content)
}
