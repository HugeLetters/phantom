//! Phantom Thieves' speeds ([SPEC: List](../../../../design/persona5/SPEC.md#list)): black figures on a slanted
//! plate, cyan down and magenta up. A dash, and a speed on the red band, is a figure as any other.

use rune::{El, Family, Shape, TextStyle, canvas_with, el, row, text};

use super::backdrop::behind;
use super::fonts;
use super::palette::{black, speed_down, speed_up};
use super::shapes::{key_seed, living, moved};
use crate::ui::{Ground, SpeedData, Ui, Way, speed};

/// The plate's height, and the room each side of its figure, which gives way before the figure does.
const HEIGHT: f32 = 18.0;
const ROOM: [f32; 2] = [3.0, 7.0];
/// How far a plate may reach out of its cell to the left, over the padding of its own and of the one before:
/// the widest speed takes nearly all of it.
const OUT: f32 = 12.0;

/// All one face, its unit too.
fn face() -> TextStyle {
    TextStyle::new(12.0, 800.0).family(Family::Named(fonts::GEOMETRIC)).italic().features("'tnum' 1").lh(HEIGHT)
}

/// The slot ([`crate::ui::speed::DrawSpeed`]).
pub fn speed(ui: &Ui, d: &SpeedData) -> El {
    let Some(value) = d.value.filter(|_| ui.ground() != Ground::Chosen) else { return speed::phantom(ui, d) };
    // Cut as in the picture that was approved, which these two figures stood in.
    let (color, seed) = match d.way {
        Way::Down => (speed_down(), key_seed("68.0 MiB/s") ^ 1),
        Way::Up => (speed_up(), key_seed("1.5 MiB/s")),
    };
    let plate = canvas_with(move |[w, h], _| {
        let corners = living(w - 4.0, h - 3.0, 2.0, 1.3, seed);
        Shape::new().fill(moved(&corners, 2.0, 1.5), color)
    });
    let plate = behind(plate.pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)));
    let [least, most] = ROOM;
    let room = || el().grow(1.0).min_w(least);
    let width = rune::text::measure(value, &[], face(), None).0 + 2.0 * most;
    let figure = text(value.to_owned()).font(face()).color(black()).truncate().help_when_truncated(value.to_owned()).min_w(0.0).shrink();
    row().w(width).h(HEIGHT).min_w(0.0).shrink().ml(-OUT).child(plate).child(room()).child(figure).child(room())
}
