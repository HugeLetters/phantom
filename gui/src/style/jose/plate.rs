//! A speed ([SPEC: List](../../../../design/persona5/SPEC.md#list-1)): slanted figures on a near-black plate, as a shop's counter
//! shows a price, its corners never quite at rest. Its figure and the line under it are cyan coming in and cream going out.

use rune::{Color, El, LineCap, TextStyle, row, text};

use kit::{TextData, Tint, Ui};

use super::backdrop::behind;
use super::fonts::figures;
use super::palette::{CREAM, DOWN, PLATE};
use super::shapes::{living, moved, seed_of};
use super::sway::swaying;

const HEIGHT: f32 = 21.0;
/// The room either side of its figure, and how far the plate reaches out of its cell's start and end, over the padding there.
const ROOM: f32 = 7.5;
const OUT: [f32; 2] = [10.0, 5.0];

fn face() -> TextStyle {
    figures(12.8).italic()
}

/// The room it takes in its cell.
pub fn size(words: &str) -> (f32, f32) {
    (rune::text::measure(words, &[], face(), None).0.ceil() + 2.0 * ROOM - OUT[0] - OUT[1], HEIGHT)
}

/// The speed `d`, going `way`.
pub fn plate(ui: &Ui, d: &TextData, way: Tint) -> El {
    let (color, turn) = match way {
        Tint::In => (Color::srgb(DOWN), 1),
        Tint::Out => (Color::srgb(CREAM), 2),
    };
    let seed = seed_of(d.key).wrapping_add(turn);
    let plate = swaying(
        ui,
        || true,
        move |[w, h], t, shape| {
            let corners = moved(&living([w - 6.0, h - 4.0], 1.3, t, seed), 3.0, 2.0);
            shape.fill(corners, Color::srgb(PLATE).alpha(0.86)).line([7.0, h - 4.4], [w - 7.0, h - 4.4], 1.2, LineCap::Butt, color)
        },
    );
    let figure = text(d.text.to_owned()).font(face()).color(color).truncate().min_w(0.0).shrink().mb(2.0);
    let long = size(d.text).0 + OUT[0] + OUT[1];
    row().w(long).h(HEIGHT).min_w(0.0).shrink().center().px(ROOM - 3.0).ml(-OUT[0]).mr(-OUT[1]).child(behind(plate)).child(figure)
}
