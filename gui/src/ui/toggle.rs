//! Toggles: a switch or a checkbox, on or off. `ui.toggle("upnp", "UPnP", on, ToggleKind::Switch)
//! .on_toggle(…).build()`.
//!
//! A toggle is a block a style draws itself ([ADR 0016]), as a button is, with one thing more: a
//! value. Phantom keeps it and the command that flips it: the slot gets `checked` in its data
//! ([`ToggleData`]) and draws from it, and a press (pointer, Space, Return on a switch) runs the
//! toggle's command through the [`ToggleWiring`], which asks Phantom to flip it. The slot never flips
//! anything itself; the next build hands it the new value. [`phantom`] is Phantom's own:
//! rune-kit's switch and checkbox, drawn as before.
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use rune::{El, Tx, TxHandler};
use rune_kit::{Checkbox, ControlSize, Switch};

use super::Ui;
use super::wiring::{Attach, Flags, Flip, Handler, Parts, ToggleWiring, Tracked, handler};

/// Which toggle it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToggleKind {
    /// A setting that takes effect at once, its label beside it on the row (Settings).
    Switch,
    /// A choice in a dialog that applies with its answer, its label drawn with it.
    Checkbox,
}

pub struct Toggle<'a> {
    ui: &'a Ui,
    key: String,
    label: String,
    kind: ToggleKind,
    checked: bool,
    toggle: Option<TxHandler>,
    /// The same flip as written, for a kit component ([`ToggleWiring::on_toggle`]).
    kit: Option<Handler>,
    first_focus: bool,
    tab_stop: bool,
    disabled: bool,
}

/// What a style's toggle slot draws ([`super::blocks::Toggle`]): the toggle's data, its value, and
/// what it's doing now.
pub struct ToggleData<'a> {
    /// What tests and menus find it by; the key of its local state ([`Ui::local`]).
    pub key: &'a str,
    /// What it sets: a switch's row shows it beside it, so the switch draws none; a checkbox
    /// draws it.
    pub label: &'a str,
    pub kind: ToggleKind,
    /// On: Phantom's value, as it is now.
    pub checked: bool,
    pub flags: Flags,
}

impl Ui {
    /// A toggle keyed `key` for `label`, showing `checked`: Phantom's value, which its
    /// [`Toggle::on_toggle`] flips.
    pub fn toggle(&self, key: impl Into<String>, label: &str, checked: bool, kind: ToggleKind) -> Toggle<'_> {
        Toggle {
            ui: self,
            key: key.into(),
            label: label.to_owned(),
            kind,
            checked,
            toggle: None,
            kit: None,
            first_focus: false,
            tab_stop: false,
            disabled: false,
        }
    }
}

impl Toggle<'_> {
    /// What a press does: flips the value in the app's state.
    pub fn on_toggle<S: 'static>(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        let f = std::rc::Rc::new(f);
        let g = f.clone();
        self.toggle = Some(TxHandler::new(move |s: &mut S, _: &mut Tx| f(s)));
        self.kit = Some(handler(move |s: &mut S, _: &mut Tx| g(s)));
        self
    }

    /// Off: it takes no press and no hover, and the style draws it so ([ADR 0016]).
    ///
    /// [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md
    #[cfg_attr(not(test), allow(dead_code, reason = "Phantom disables no toggle yet"))]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// First in the Tab order, so a page of settings that opens focuses it.
    pub fn first_focus(mut self, first: bool) -> Self {
        self.first_focus = first;
        self
    }

    /// Tab reaches it with Full Keyboard Access off ([`super::tab_stop`]): for a sheet's controls,
    /// which all are Tab stops.
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// The toggle as the look's style draws it, with Phantom's behaviour attached: to the part the
    /// slot picked, or to all it drew.
    pub fn build(self) -> El {
        let ui = self.ui;
        let parts = Parts {
            key: self.key.clone(),
            label: self.label.clone(),
            disabled: self.disabled,
            press: self.toggle,
            when_disabled: None,
            takes_focus: true,
            first_focus: self.first_focus,
            tab_stop: self.tab_stop,
            default: false,
            on_part: None,
        };
        let wiring =
            ToggleWiring::new(Flip::new(self.kind, self.checked, self.kit), parts, ui.local::<Tracked>(&self.key), ui.locals.clone());
        let data = ToggleData { key: &self.key, label: &self.label, kind: self.kind, checked: self.checked, flags: wiring.flags() };
        #[cfg(test)]
        super::wiring::BUILT.with(|b| b.borrow_mut().push((self.key.clone(), data.flags)));
        let drawn = (ui.blocks.toggle)(ui, &data, &wiring);
        assert!(
            !wiring.left_in_hand(),
            "control {}: a kit component was given the control's parts and not put in place with `hand_over`",
            self.key
        );
        if wiring.claimed() { drawn } else { wiring.attach(drawn) }
    }
}

/// Phantom's toggle: rune-kit's switch (small, its track off the look's strong border color, so it
/// shows on a light card too, its label for assistive technology only) or checkbox, each with
/// the kit's focus ring on its control, which the wiring leaves alone. The switch leaves the wiring to be attached to
/// all of it. Disabled, both fade as Phantom's buttons and fields do, to half, the checkbox's label
/// with it.
pub fn phantom(ui: &Ui, t: &ToggleData, wiring: &ToggleWiring) -> El {
    match t.kind {
        ToggleKind::Switch => {
            let mut k = ui.k.clone();
            k.c.layer_04 = k.c.border_strong;
            // The kit dims a disabled switch itself.
            Switch::new(t.checked).label(t.label).hide_label().control_size(ControlSize::Small).disabled(t.flags.disabled).build(&k)
        }
        // Keyed on itself, not around it: in a dialog's column it stretches to the line's width, and
        // all of it takes the pointer.
        ToggleKind::Checkbox => {
            // The kit greys a disabled box but leaves its label; the whole is dimmed as a button is.
            let checkbox = Checkbox::new(t.checked).label(t.label).disabled(t.flags.disabled).build(&ui.k);
            let checkbox = ui.k.disabled_dim(checkbox, t.flags.disabled);
            wiring.attach_with(checkbox, Attach { key: false, ..Attach::ALL }).key(wiring.key().to_owned())
        }
    }
}
