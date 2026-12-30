//! The color picker's square and bar: the colors as they are, a thin line round each. What's picked has the parent's mark on
//! the square, and beside the bar a small triangle that points at it. With the keyboard one has the thin outline every control
//! has.

use std::rc::Rc;

use rune::{Color, El, Path, Shape, canvas_with, el};

use super::capsule::{edged, outline};
use super::float::ROUND;
use super::motion::{Doing, Motion, PAD, drawn};
use super::palette::Palette;
use kit::{Picker, PickerData, PickerField, Ui};

/// The triangle beside the bar: how wide and tall, and how far its tip is from the bar.
const POINTER: [f32; 2] = [7.0, 10.0];
const CLEAR: f32 = 3.5;

/// The picker's slot, in `pal`; the `parents` puts the mark at the color picked on the square.
pub fn picker(ui: &Ui, d: &PickerData, field: El, pal: &Rc<Palette>, parents: &Picker) -> El {
    let (w, h) = d.size;
    let motion = Motion::of(ui, d.key, Doing { focused: d.focused, ..Default::default() });
    let (c, dark) = (pal.controls, pal.skin.deep);
    let ring = drawn(ui, &motion, move |m, [w, h]| match m.at.focus {
        much if much > 0.0 => outline(Shape::new(), [PAD, PAD, w, h], ROUND, much, c.outline, Some(dark)),
        _ => Shape::new(),
    });
    let line = drawn(ui, &motion, move |_, [w, h]| edged(Shape::new(), [PAD, PAD, w, h], ROUND, 1.0, c.edge));
    let field = match d.field {
        PickerField::Square => parents(ui, d, field),
        PickerField::Bar => field,
    };
    let pointer = (d.field == PickerField::Bar).then(|| pointer(d.at.1, c.outline));
    el().size(w, h).child(ring).child(field.no_focus_ring()).child(line).children(pointer)
}

/// The triangle left of the bar, its tip level with `y`.
fn pointer(y: f32, ink: Color) -> El {
    let [w, h] = POINTER;
    canvas_with(move |[w, h], _| Shape::new().fill_path(&Path::new().polygon([[0.0, 0.0], [w, h / 2.0], [0.0, h]]), ink))
        .absolute(-CLEAR - w, y - h / 2.0)
        .size(w, h)
        .instant_changes()
        .inert()
        .a11y_hidden()
}
