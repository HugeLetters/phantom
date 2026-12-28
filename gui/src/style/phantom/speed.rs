//! Phantom's speeds: each a figure like any other in its column.

use rune::El;

use crate::ui::{Role, SpeedData, Ui};

pub fn speed(ui: &Ui, d: &SpeedData) -> El {
    let figure = ui.text(Role::Value, d.words()).column().in_cell();
    match d.finer {
        Some(finer) => figure.help(finer),
        None => figure,
    }
}
