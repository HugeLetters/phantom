//! Phantom Thieves' speeds ([SPEC: List](../../design/persona5/SPEC.md#list)): black figures on a slanted
//! plate, cyan down and magenta up. A dash, and a speed on the red band, is the plain one in this look's type.

use std::rc::Rc;

use rune::{El, Family, Shape, TextStyle, canvas_with, el, row, text};

use super::backdrop::behind;
use super::fonts;
use super::palette::Palette;
use super::shapes::{activation_seed, living};
use kit::speed::DrawSpeed;
use kit::{Ground, SpeedData, Way};

/// The plate's height, and the room each side of its figure, which gives way before the figure does.
const HEIGHT: f32 = 18.0;
const ROOM: [f32; 2] = [1.0, 7.0];
/// How far a plate may reach out of its cell to the left: over the cell's own padding, where its column ends and would
/// cut it flat. The widest speed takes all of it.
const OUT: f32 = super::CELL_PAD;

/// All one face, its unit too.
fn face() -> TextStyle {
    TextStyle::new(12.0, 800.0).family(Family::Named(fonts::GEOMETRIC)).italic().features("'tnum' 1").lh(HEIGHT)
}

/// A plate over all the width of a `w` × `h` box: slanted either way, each corner a little off, its own way for
/// each torrent and each direction. By neither its figure nor the time: it changes with nothing. With less
/// than its most `room` beside its figure its ends stand straighter, so the figure stays on it.
fn cut(w: f32, h: f32, seed: u32, room: f32) -> Vec<[f32; 2]> {
    let corners = living(w - 4.0, h - 3.0, 1.8, 1.3, seed);
    let (left, right) = corners.iter().fold((f32::MAX, f32::MIN), |(l, r), p| (l.min(p[0]), r.max(p[0])));
    let lean = (room / ROOM[1]).clamp(0.0, 1.0);
    let across = |x: f32| {
        let x = (x - left) * w / (right - left);
        if x < w / 2.0 { x * lean } else { w - (w - x) * lean }
    };
    corners.into_iter().map(|[x, y]| [across(x), y + 1.5]).collect()
}

/// The slot, over the `plain` speed.
pub fn block(pal: Palette, plain: DrawSpeed) -> DrawSpeed {
    Rc::new(move |ui, d| match d.value {
        Some(value) if ui.ground() != Ground::Chosen => speed(pal, d, value),
        _ => plain(ui, d),
    })
}

fn speed(pal: Palette, d: &SpeedData, value: &str) -> El {
    let (color, seed) = match d.way {
        Way::Down => (pal.speed_down, activation_seed(d.key, 1)),
        Way::Up => (pal.speed_up, activation_seed(d.key, 2)),
    };
    let words = rune::text::measure(value, &[], face(), None).0;
    let plate = canvas_with(move |[w, h], _| Shape::new().fill(cut(w, h, seed, (w - words) / 2.0), color));
    let plate = behind(plate.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    let [least, most] = ROOM;
    let room = || el().grow(1.0).min_w(least);
    let width = words + 2.0 * most;
    let figure = text(value.to_owned()).font(face()).color(pal.black).truncate().min_w(0.0).shrink();
    // A tooltip of the figure's own would win over the plate's, which says more.
    let figure = if d.finer.is_none() { figure.help_when_truncated(value.to_owned()) } else { figure };
    let speed = row().w(width).h(HEIGHT).min_w(0.0).shrink().ml(-OUT).child(plate).child(room()).child(figure).child(room());
    match d.finer {
        Some(finer) => speed.help(finer),
        None => speed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each a little different, none past its cell's ends (whose edge would cut it flat) nor into its figure.
    #[test]
    fn the_plates_are_cut_each_its_own_way_and_clear_of_their_figures() {
        let h = HEIGHT;
        let mut seen: Vec<Vec<[f32; 2]>> = Vec::new();
        for id in 0..200 {
            for (way, w, room) in [(1, 74.0, ROOM[1]), (2, 74.0, ROOM[1]), (1, 84.0, ROOM[0])] {
                let c = cut(w, h, activation_seed(&id.to_string(), way), room);
                let [tl, tr, br, bl] = c[..] else { panic!("four corners") };
                assert!(c.iter().all(|p| (-1e-3..=w + 1e-3).contains(&p[0]) && (-1.5..=h + 1.5).contains(&p[1])), "{id}: {c:?}");
                assert!(tl[0].max(bl[0]) <= room && tr[0].min(br[0]) >= w - room, "{id}: over its figure: {c:?}");
                assert!(!seen.contains(&c), "{id}: cut as another");
                seen.push(c);
            }
        }
    }
}
