//! The warning sign of Phantom Thieves ([SPEC: List](../../design/persona5/SPEC.md#list)). A status that
//! warns, a torrent short of disk space, has the notices' star in yellow, turning slowly under a black "!" that
//! stands upright. The other signs, a line's and a notice's, go with something to read: they're the star cut out of
//! one colour ([`super::icons`]), and stand still.
//!
//! The star turns by [`Ui::turning`], its shape cut anew for each picture: no view is built for one, and it stands wherever what never stops does.

use std::rc::Rc;

use rune::{El, Path, Shape, canvas, el};

use super::icons;
use super::palette::Palette;
use super::shapes::turned;
use kit::mark::DrawMark;
use kit::{Icon, Mark, Ui};

/// Seconds once round, and from one picture to the next.
const ROUND: f64 = 7.85;
const PICTURE: f64 = 1.0 / 30.0;
/// How far across the star is in its place's sizes: 20 points over Phantom's 14.
const ACROSS: f32 = 20.0 / 14.0;
/// How far right of its place's middle it's drawn, in the same: off its word, into the padding after it.
const ASIDE: f32 = 3.0 / 14.0;
/// The star on its icon's 24 x 24 box: its middle, and how far its points reach.
const MIDDLE: f32 = 12.0;
const REACH: f32 = 11.0;

/// The mark's slot, over the `plain` mark.
pub fn block(pal: Palette, plain: DrawMark) -> DrawMark {
    Rc::new(move |ui, d| match d.mark {
        Mark::Icon { icon: Icon::Warning, size } if d.live => star(pal, ui, d.key, size),
        Mark::Icon { .. } | Mark::Dot => plain(ui, d),
    })
}

fn star(pal: Palette, ui: &Ui, key: &str, size: f32) -> El {
    // Room for its longest point, whichever way that points.
    let side = size * ACROSS * 1.1;
    let [left, top] = [ASIDE * size, 0.0].map(|aside| (size - side) / 2.0 + aside);
    let scale = size * ACROSS / (2.0 * REACH);
    let host = el().key(key.to_owned()).size(size, size).instant_changes().inert();
    ui.turning(key, host, [ROUND, PICTURE], move |at, _| {
        canvas(draw(pal, at.get(), side / 2.0, scale)).size(side, side).absolute(left, top).instant_changes()
    })
}

/// The star `at` of the way round, about (`middle`, `middle`), and its "!".
fn draw(pal: Palette, at: f32, middle: f32, scale: f32) -> Shape {
    let [star, bar, dot] = icons::warning_parts();
    let star = turned(&star, at * std::f32::consts::TAU, MIDDLE, MIDDLE);
    let parts = [(star, pal.yellow), (bar, pal.black), (dot, pal.black)];
    parts.into_iter().fold(Shape::new(), |shape, (part, color)| {
        let part: Vec<_> = part.iter().map(|p| p.map(|v| middle + (v - MIDDLE) * scale)).collect();
        shape.fill_path(&Path::new().polygon(part), color)
    })
}
