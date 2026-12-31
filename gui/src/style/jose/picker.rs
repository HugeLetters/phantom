//! The color picker's square and bar: each in a cream rim cut by hand. The picked color is in a small round mark on both, filled with it.

use rune::{Color, El, LineCap, Shape, canvas_with};

use kit::{PickerData, PickerField, Ui};

use super::backdrop::behind;
use super::palette::{CREAM, INK};
use super::shapes::{Outline, circle, moved, rounded, turned};

pub fn picker(ui: &Ui, d: &PickerData, field: El) -> El {
    let ((w, h), at, picked) = (d.size, d.at, d.color);
    let lean = if d.field == PickerField::Square { 0.005 } else { -0.007 };
    let frame = behind(canvas_with(move |[w, h], _| {
        // Its field's own corners are round; what's behind them is the rim's.
        let edge = |out: f32, r: f32| -> Outline { moved(&rounded(w + 2.0 * out, h + 2.0 * out, r), -out, -out) };
        Shape::new().fill(turned(&edge(2.8, 5.0), lean, [w / 2.0, h / 2.0]), Color::srgb(CREAM))
    }));
    let mark = rune::canvas(mark(at.into(), picked)).size(w, h).pin(Some(0.0), Some(0.0), None, None).instant_changes().inert();
    let field = field.focus_ring(2.0, 4.0, ui.tokens().c.border_focus);
    rune::el().size(w, h).child(frame).child(field).child(mark)
}

/// A disc of the picked color in a cream ring, dark on both its sides, so it shows on any color.
fn mark([x, y]: [f32; 2], picked: Color) -> Shape {
    let dark = Color::srgb(INK).alpha(0.6);
    Shape::new().fill(circle(x, y, 7.0), picked).stroke_with(circle(x, y, 7.6), true, 3.6, LineCap::Round, dark).stroke_with(
        circle(x, y, 7.6),
        true,
        2.0,
        LineCap::Round,
        Color::srgb(CREAM),
    )
}
