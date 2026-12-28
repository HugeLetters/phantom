//! Phantom's divider: a grip in its middle, the same whatever the pointer does.

use rune::{El, el};

use crate::ui::{DividerData, Ui};

pub fn divider(ui: &Ui, _: &DividerData, gap: El) -> El {
    gap.child(el().w(36.0).h(4.0).radius(2.0).fill(ui.tokens().c.border_weak))
}
