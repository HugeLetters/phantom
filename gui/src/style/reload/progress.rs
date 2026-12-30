//! The progress bar: a flat leaning gauge, dark with a thin line round it, and its number. Coming down it fills in the
//! look's light color, and all there it's the look's blue or green; one that failed is red, cut in two. None of them
//! moves, so a list at work draws nothing between its numbers.

use std::rc::Rc;

use rune::{Color, El, Shape, canvas_with, el, row};

use super::palette::Palette;
use super::text::{NUMBER, UNIT};
use super::{On, fonts, on};
use kit::{Bar, Doing, ProgressData, Ui, percent, with_units};

/// How tall it is, and the line round it.
const TALL: f32 = 12.4;
const RIM: f32 = 1.1;
/// The dark inside its left and right sides, its top and its foot: heavier at the lower right.
const INSIDE: [f32; 4] = [2.5, 3.6, 2.0, 3.0];
/// The least of a fill that shows.
const LEAST: f32 = 1.6;
/// How far in it starts, so its lean stays clear of the column before it.
const START: f32 = 3.0;
/// The number's room, and between the two.
const NUMBER_ROOM: f32 = 38.0;
const GAP: f32 = 5.0;
/// The number's weight, a step over the other columns'.
const WEIGHT: f32 = 500.0;
/// How far it leans, as a status's word does beside it, in degrees.
const LEAN: f32 = 18.0;

/// How far something `h` tall leans.
fn leans(h: f32) -> f32 {
    h * LEAN.to_radians().tan()
}

/// What a gauge shows.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// Filled this far, 0.0 to 1.0, by what goes on.
    Coming(f32),
    Finished,
    Paused(f32),
    /// Checked, or moved.
    Checked(f32),
    Empty,
    Failed,
}

fn kind(doing: Doing, bar: Bar, off: bool) -> Kind {
    match bar {
        Bar::Unknown if doing == Doing::Failed => Kind::Failed,
        Bar::Unknown | Bar::NotYet => Kind::Empty,
        Bar::Fraction(f) => {
            let f = f.clamp(0.0, 1.0);
            match doing {
                _ if off => Kind::Paused(f),
                Doing::Paused => Kind::Paused(f),
                Doing::Checking | Doing::Moving => Kind::Checked(f),
                Doing::Sharing | Doing::Done => Kind::Finished,
                _ if f >= 1.0 => Kind::Finished,
                _ => Kind::Coming(f),
            }
        }
    }
}

/// The gauge in a box `w` wide, as `on` the scenery or the white bar.
fn gauge(pal: &Palette, kind: Kind, on: On, w: f32) -> Shape {
    let (g, dark) = (&pal.gauge, pal.gauge.dark);
    // Its sides lean about the middle of its height.
    let leaning =
        |x0: f32, x1: f32, y0: f32, y1: f32| [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| [x + leans(TALL / 2.0 - y), y]);
    let whole = leaning(0.0, w, 0.0, TALL);
    let rim = match kind {
        Kind::Failed => g.failed,
        _ if on == On::Bar => pal.skin.word_on_bar,
        _ => g.rim,
    };
    // As far out at its sides, which lean, as over it.
    let side = RIM / LEAN.to_radians().cos();
    let round = leaning(-side, w + side, -RIM, TALL + RIM);
    let d = Shape::new().fill(round, rim).fill(whole, dark);
    let [left, right, top, foot] = INSIDE;
    let (x0, x1, y0, y1) = (left, w - right, top, TALL - foot);
    let part = |from: f32, to: f32| leaning(from.max(x0), to.min(x1), y0, y1);
    let fill = |d: Shape, f: f32, ink: Color| if f > 0.0 { d.fill(part(x0, (x0 + (x1 - x0) * f).max(x0 + LEAST)), ink) } else { d };
    match kind {
        Kind::Coming(f) => fill(d, f, g.live),
        Kind::Finished => fill(d, 1.0, g.finished),
        Kind::Paused(f) => fill(d, f, g.paused),
        Kind::Checked(f) => fill(d, f, g.checked),
        Kind::Empty => d,
        Kind::Failed => {
            let middle = w / 2.0;
            d.fill(part(x0, middle - 2.5), g.failed).fill(part(middle + 3.5, x1), g.failed)
        }
    }
}

/// The progress bar's slot, in `pal`.
pub fn bar(ui: &Ui, d: &ProgressData, pal: &Rc<Palette>) -> El {
    let (kind, on) = (kind(d.doing, d.bar, ui.is_off()), on(ui));
    let value = match d.bar {
        Bar::Fraction(f) => Some(f.clamp(0.0, 1.0)),
        Bar::Unknown | Bar::NotYet => None,
    };
    let colors = pal.clone();
    let drawn = canvas_with(move |[w, _], _| gauge(&colors, kind, on, w)).pin(Some(START), Some(0.0), Some(leans(TALL) / 2.0), Some(0.0));
    let bar = el().key("progress-bar").grow(1.0).min_w(0.0).h(TALL).child(drawn).role("progressbar");
    let bar = match value {
        Some(v) => bar.range_value((f64::from(v) * 1e4).round() / 1e4, 0.0, 1.0).a11y_value(percent(v)),
        None => bar.a11y_hidden(),
    };
    let ink = on.ink(pal);
    let unit = if on == On::Scenery { pal.skin.muted } else { ink };
    let shown = value.map_or_else(|| "–".into(), percent);
    let number = with_units(&shown).into_iter().map(|(t, is_unit)| {
        let (font, ink) = if is_unit { (fonts::unit(UNIT), unit) } else { (fonts::number(NUMBER.0, WEIGHT), ink) };
        rune::text(t).font(font.lh(20.0)).color(ink)
    });
    let number = row().w(NUMBER_ROOM).h(20.0).items_baseline().justify_end().gap(1.0).children(number.collect::<Vec<_>>());
    row().w_full().gap(GAP).center_y().child(bar).child(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_all_there_is_finished_while_others_come_and_one_thats_off_is_stopped() {
        assert_eq!(kind(Doing::Sharing, Bar::Fraction(1.0), false), Kind::Finished);
        assert_eq!(kind(Doing::Running, Bar::Fraction(0.5), false), Kind::Coming(0.5));
        assert_eq!(kind(Doing::Running, Bar::Fraction(0.5), true), Kind::Paused(0.5));
        assert_eq!(
            kind(Doing::Queued, Bar::Fraction(0.5), false),
            Kind::Coming(0.5),
            "waiting to move, as what comes down, standing still"
        );
        assert_eq!(kind(Doing::Checking, Bar::Fraction(1.0), false), Kind::Checked(1.0));
        assert_eq!(kind(Doing::Paused, Bar::NotYet, false), Kind::Empty);
    }
}
