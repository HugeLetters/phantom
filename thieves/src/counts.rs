//! A torrent's numbers on the Info tab, as the game's results screen has them: each figure large and heavy on a slab thrown a little
//! askew, what it is on a tag over the slab's corner. The first slab is off-white, the next red.

use std::rc::Rc;

use rune::{El, Family, Shape, TextStyle, canvas, el, row, text};

use super::fonts;
use super::lettering::{self, Base};
use super::palette::Palette;
use super::shapes::{inflate, moved};
use super::text::figures as heavy;
use kit::{Count, Counts, Cut, with_units};

/// The row's height: three of the Info tab's lines.
const HEIGHT: f32 = 78.0;
const SLAB: f32 = 48.0;
/// The figure's size, and its unit's.
const SIZE: [f32; 2] = [38.0, 20.0];
/// The room either side of a figure on its slab, and the least a slab is wide.
const PAD: [f32; 2] = [26.0, 30.0];
const LEAST: f32 = 168.0;
const TAG: f32 = 14.0;

pub fn block(pal: Palette) -> Counts {
    Counts { height: HEIGHT, apart: 6.0, draw: Rc::new(move |_, i, count| slab(pal, i, count)) }
}

fn slab(pal: Palette, i: usize, figure: &Count) -> El {
    let (ground, ink, tag, on_tag) =
        if i == 0 { (pal.paper, pal.black, pal.black, pal.paper) } else { (pal.primary, pal.bright_on_primary, pal.paper, pal.black) };
    let parts: Vec<(String, TextStyle)> = with_units(figure.value)
        .into_iter()
        .map(|(part, unit)| {
            let font = if unit { TextStyle::new(SIZE[1], 800.0).family(Family::Named(fonts::ROUNDED)) } else { heavy(SIZE[0]) };
            (part, font)
        })
        .collect();
    let words: f32 = parts.iter().map(|(part, font)| rune::text::advance(part, *font)).sum();
    let w = (words + PAD[0] + PAD[1]).max(LEAST).ceil();
    let top = HEIGHT - SLAB - 11.0;
    // Each leans its own way.
    let q = if i == 0 {
        [[9.0, 2.0], [w + 4.0, -4.0], [w - 9.0, SLAB - 1.0], [-3.0, SLAB + 3.0]]
    } else {
        [[13.0, -3.0], [w + 2.0, 2.0], [w - 7.0, SLAB + 4.0], [1.0, SLAB - 2.0]]
    };
    let shape = Shape::new().fill(moved(&q, 5.0, 5.0), if i == 0 { pal.primary } else { pal.paper }).fill(inflate(&q, 2.4), pal.black);
    let drawing = canvas(shape.fill(q.to_vec(), ground)).size(w, SLAB).absolute(0.0, top).inert();
    let figures = parts.into_iter().map(|(part, font)| text(part).font(font).color(ink));
    let value = row().items_baseline().children(figures.collect::<Vec<_>>());
    let value = row().size(w, SLAB).absolute(-1.0, top - 1.0).center().child(value);

    let glyphs = lettering::glyphs(figure.label, figure.label, Base::Geometric, TAG, 20.0);
    let wide = lettering::width(&glyphs) + 18.0;
    let t = [[2.0, 1.0], [wide + 3.0, -2.0], [wide - 2.0, 20.0], [-2.0, 21.0]];
    let plate = Shape::new().fill(inflate(&t, 2.0), if i == 0 { pal.paper } else { pal.black }).fill(t.to_vec(), tag);
    let words = lettering::line(&glyphs, on_tag, tag, 20.0, Cut::Never);
    let tag = el().size(wide, 20.0).absolute(-2.0, 2.0).rotate(-0.035);
    let tag = tag.child(canvas(plate).size(wide, 20.0).absolute(0.0, 0.0).inert()).child(row().absolute(9.0, 0.0).child(words));
    el().size(w, HEIGHT).child(drawing).child(value).child(tag)
}
