//! Phantom's column grip: a tint over the title under the pointer, and over the column being moved.

use rune::El;

use kit::{GripData, Ui};

pub fn column_grip(ui: &Ui, d: &GripData, _: bool, grip: El) -> El {
    let grip = grip.radius(ui.tokens().radius.sm).hover(ui.tokens().c.hover);
    if d.pressed { grip.fill(ui.colors().grip_active) } else { grip }
}
