//! Phantom's color picker: the square and the bar in the look's corners, each with a white mark at the picked color.

use rune::{Color, El, Shadow, el};

use kit::{PickerData, PickerField, Ui};

/// The picked mark's ring: white, with a dark shadow round it, so it shows on any color. A fixed
/// pair on purpose, not a style's colors: the mark sits on the picked color, not on the look.
const MARK_RING: Color = Color::WHITE;
const MARK_RING_WIDTH: f32 = 2.0;
/// The shadow's black, as an alpha.
const MARK_SHADOW: f32 = 0.45;

pub fn picker(ui: &Ui, d: &PickerData, field: El) -> El {
    let ((w, _), (x, y)) = (d.size, d.at);
    let mark = match d.field {
        PickerField::Square => el().absolute(x - 6.0, y - 6.0).size(12.0, 12.0).radius(6.0),
        PickerField::Bar => el().absolute(2.0, y - 3.0).size(w - 4.0, 6.0).radius(3.0),
    };
    let mark = mark
        .border(MARK_RING_WIDTH, MARK_RING)
        .box_shadow(Shadow { spread: 1.0, color: Color::BLACK.alpha(MARK_SHADOW), ..Default::default() })
        .a11y_hidden()
        .inert();
    field.focus_ring(2.0, 1.0, ui.tokens().c.border_focus).child(mark)
}
