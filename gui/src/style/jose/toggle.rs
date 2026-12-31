//! The shop's switch ([`super::switch`]), and what its toggles share. What one is set to shows in its shape
//! and its words, never in its color alone. At rest nothing in one moves; under the pointer it swells and glows, a press sinks it, off it's
//! faint.

use rune::El;

use kit::blocks::Toggle;
use kit::{Spring, ToggleData, ToggleKind, ToggleWiring, Ui};

use super::button::Amounts;
use super::switch::switch;

/// The toggle's slot: the switch is the shop's, a checkbox its `parent`'s.
pub fn toggle(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring, parent: &Toggle) -> El {
    match t.kind {
        ToggleKind::Switch => switch(ui, t.key, t.checked, t.flags),
        ToggleKind::Checkbox => parent(ui, t, wiring),
    }
}

/// How far to being on `name` of the control `key` has got: 0 off, 1 on, a little past either as it arrives.
pub(super) fn set(ui: &Ui, key: &str, name: &'static str, on: bool, spring: Spring) -> f32 {
    let to = f32::from(u8::from(on));
    if ui.reduced_motion() { to } else { ui.spring(key, name, to, spring) }
}

/// The pose every one of them has: swollen under the pointer, sunk while it's held, faint while it's off.
pub(super) fn posed(a: Amounts, el: El) -> El {
    let swollen = 1.0 + 0.07 * a.over;
    el.scale(swollen + (0.92 - swollen) * a.held).opacity(1.0 - 0.58 * a.off).instant_changes()
}
