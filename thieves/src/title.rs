//! A few words as large as their room takes, in ransom letters on off-white slabs thrown askew, a slab for each line.

use rune::{El, Shape, canvas, col, el, row};

use super::lettering::{self, Base, Glyph};
use super::palette::Palette;
use super::shapes::{inflate, moved};
use kit::Cut;

pub struct Title<'a> {
    pub text: &'a str,
    /// The room for it, and the largest it's set.
    pub room: [f32; 2],
    pub most: f32,
}

/// How far a slab is turned, in radians.
const TURNS: f32 = -0.045;

/// The lines of `words` with letters `size` large.
fn lines(words: &str, size: f32, room: f32) -> Vec<Vec<Glyph>> {
    lettering::wrap(lettering::glyphs(words, words, Base::Geometric, size, size * 1.16), room)
}

pub fn title(pal: Palette, t: &Title) -> El {
    let pad = |size: f32| size * 0.42;
    let fits = |size: &f32| {
        let lines = lines(t.text, *size, t.room[0] - 2.0 * pad(*size));
        let wide = lines.iter().map(|l| lettering::width(l)).fold(0.0, f32::max) + 2.0 * pad(*size);
        wide <= t.room[0] && lines.len() as f32 * size * 1.30 <= t.room[1]
    };
    let sizes = (0..80).map(|i| t.most - i as f32 * 1.5).filter(|s| *s >= 17.0);
    let size = sizes.clone().find(fits).unwrap_or(17.0);
    let high = size * 1.16;
    let slabs = lines(t.text, size, t.room[0] - 2.0 * pad(size)).into_iter().enumerate().map(|(i, glyphs)| {
        let w = lettering::width(&glyphs) + 2.0 * pad(size);
        let k = size / 20.0;
        let q = [[1.0 * k, -0.5 * k], [w + 2.5 * k, -2.6 * k], [w - 1.8 * k, high + 0.8 * k], [-1.6 * k, high + 1.9 * k]];
        let falls = 2.2 * k;
        let shape = Shape::new().fill(moved(&q, falls, falls), pal.primary).fill(inflate(&q, 1.8), pal.black).fill(q.to_vec(), pal.paper);
        let words = lettering::line(&glyphs, pal.black, pal.paper, high, Cut::Never);
        let drawing = canvas(shape).size(w, high).absolute(0.0, 0.0).inert();
        el().size(w, high).ml(i as f32 * size * 0.55).child(drawing).child(row().absolute(pad(size), 0.0).child(words))
    });
    col().items_start().gap(size * 0.10).rotate(TURNS).origin(0.0, 0.5).children(slabs.collect::<Vec<_>>())
}
