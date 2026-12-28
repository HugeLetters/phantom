//! Phantom's status dot: a small disc.

use std::rc::Rc;

use rune::el;

use crate::ui::{StatusData, StatusDot, Ui};

/// How wide it is.
const SIZE: f32 = 7.0;

pub fn block() -> StatusDot {
    let draw = |ui: &Ui, d: &StatusData| el().size(SIZE, SIZE).radius(SIZE / 2.0).fill(ui.tone_color(d.tone));
    StatusDot { draw: Rc::new(draw), width: SIZE }
}
