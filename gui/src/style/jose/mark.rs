//! The shop's marks ([SPEC: Status bar](../../../../design/persona5/SPEC.md#status-bar-1)). The connection is a moon: it waxes while Phantom
//! connects, is full once it has, half while something's off, and new when there's none. A torrent short of space has a soft lemon triangle, navy on
//! a chosen row. The rest are the parent's.

use rune::{Color, El, LineCap, Shape, canvas_with, el};

use kit::mark::DrawMark;
use kit::{Glide, Icon, Mark, MarkData, Moves, Spring, Tone, Ui};

use super::backdrop::behind;
use super::palette::{LEMON, NAVY};
use super::shapes::{Outline, circle, ease, phase, soft};
use super::text::on_flag;

/// The moon's room and its radius, lit and with its navy edge.
const MOON: [f32; 2] = [18.0, 16.0];
const RADII: [f32; 2] = [5.9, 7.4];
/// Seconds it takes to wax, and to begin again.
const WAXES: f64 = 2.5;
const ROUND: f64 = 3.0;
const FILLS: Spring = Spring { omega: 5.0, zeta: 1.0 };
const DROPS: Spring = Spring { omega: 11.0, zeta: 1.0 };
/// The triangle's box.
const SIGN: [f32; 2] = [17.0, 15.0];

/// The mark's slot, over its `parent`'s.
pub fn mark(ui: &Ui, d: &MarkData, parent: &DrawMark) -> El {
    match d.mark {
        Mark::Dot if d.live => moon(ui, d),
        Mark::Icon { icon: Icon::Warning, size } if d.live => short_of_space(ui, size),
        Mark::Icon { icon, size } if !d.live => super::notice::sign(ui, icon, size).unwrap_or_else(|| parent(ui, d)),
        Mark::Dot | Mark::Icon { .. } => parent(ui, d),
    }
}

/// How much of the moon is lit.
#[derive(Clone, Default)]
struct Moon {
    /// What it goes to; `None` while Phantom connects, when it waxes over and over.
    to: Option<f32>,
    since: Option<f64>,
    still: bool,
    lit: Glide,
    at: f32,
}

impl Moves for Moon {
    fn step(&mut self, now: f64) -> bool {
        let Some(to) = self.to else {
            let since = *self.since.get_or_insert(now);
            self.at = if self.still { 0.5 } else { ease(0.0, WAXES as f32, (now - since).rem_euclid(ROUND) as f32) };
            self.lit = Glide::going(self.at, 0.0, now);
            return !self.still;
        };
        self.since = None;
        self.at = if self.still { self.lit.land(to, now) } else { self.lit.toward(to, if to > self.at { FILLS } else { DROPS }, now) };
        !self.lit.rests()
    }
}

fn moon(ui: &Ui, d: &MarkData) -> El {
    let to = match d.tone {
        Tone::Muted => None,
        Tone::Error => Some(0.0),
        Tone::Warning => Some(0.5),
        Tone::Normal | Tone::Good => Some(1.0),
    };
    let moon = ui.moves::<Moon>(d.key, |m| (m.to, m.still) = (to, ui.reduced_motion()));
    let on_its_way = moon.borrow().on_its_way();
    let draw = move |[w, h]: [f32; 2], shape: Shape| {
        let (at, [lit, dark]) = ([w / 2.0, h / 2.0], RADII);
        let shape = shape.fill(circle(at[0], at[1], dark), Color::srgb(NAVY));
        let full = moon.borrow().at;
        // A new one has no edge of light either.
        let slices = if full > 0.02 { phase(at, lit, full) } else { Vec::new() };
        slices.into_iter().fold(shape, |shape, slice| shape.fill(slice, Color::srgb(LEMON)))
    };
    let drawing = if on_its_way {
        ui.canvas_on_clock(|_| f64::INFINITY, move |size, _, shape| draw(size, shape))
    } else {
        canvas_with(move |size, _| draw(size, Shape::new()))
    };
    el().size(MOON[0], MOON[1]).child(behind(drawing))
}

/// The sign takes the room of an icon `size` wide, and is drawn a little past it.
fn short_of_space(ui: &Ui, size: f32) -> El {
    let (fill, ink) = if on_flag(ui) { (NAVY, LEMON) } else { (LEMON, NAVY) };
    let ([w, h], [fill, ink]) = (SIGN, [fill, ink].map(Color::srgb));
    let corners: Outline = vec![[w / 2.0, 0.5], [w - 0.5, h - 0.5], [0.5, h - 0.5]];
    let sign = Shape::new()
        .fill(soft(&corners, 2.2), fill)
        .line([w / 2.0, 5.0], [w / 2.0, 9.2], 1.9, LineCap::Round, ink)
        .fill(circle(w / 2.0, 11.9, 1.15), ink);
    el().size(size, size).child(rune::canvas(sign).size(w, h).absolute((size - w) / 2.0 + 1.5, (size - h) / 2.0).inert())
}
