//! Phantom's toggle: rune-kit's switch (small, its track off the look's strong border color, so it
//! shows on a light card too, its label for assistive technology only) or checkbox, each with
//! the kit's focus ring on its control, which the wiring leaves alone. The switch leaves the wiring to be attached to
//! all of it. Disabled, both fade as Phantom's buttons and fields do, to half, the checkbox's label
//! with it.

use rune::El;
use rune_kit::{Checkbox, ControlSize, Switch};

use crate::ui::wiring::Attach;
use crate::ui::{ToggleData, ToggleKind, ToggleWiring, Ui};

pub fn toggle(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring) -> El {
    match t.kind {
        ToggleKind::Switch => {
            let mut k = ui.tokens().clone();
            k.c.layer_04 = k.c.border_strong;
            // The kit dims a disabled switch itself.
            Switch::new(t.checked).label(t.label).hide_label().control_size(ControlSize::Small).disabled(t.flags.disabled).build(&k)
        }
        // Keyed on itself, not around it: in a dialog's column it stretches to the line's width, and
        // all of it takes the pointer.
        ToggleKind::Checkbox => {
            // The kit greys a disabled box but leaves its label; the whole is dimmed as a button is.
            let checkbox = Checkbox::new(t.checked).label(t.label).disabled(t.flags.disabled).build(ui.tokens());
            let checkbox = ui.tokens().disabled_dim(checkbox, t.flags.disabled);
            wiring.attach_with(checkbox, Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
        }
    }
}
