//! A control's wiring ([ADR 0016]): everything Phantom does for a control a style draws itself.
//! The style's slot builds the element, of its own size and shape; the [`Wiring`] it's handed
//! puts Phantom's behaviour on it:
//! - the key tests, scripts and menus find it by;
//! - the press, by pointer, Space and (for the default button) Return;
//! - focus: a Tab stop, first in the Tab order, the default button;
//! - the press on a dim control that says why it's off;
//! - accessibility: its role, its name, whether it's off;
//! - the [`Flags`] it hands the slot next frame: hovered, pressed, focused.
//!
//! By default Phantom attaches it to the whole element the slot returns. A slot that wants a
//! smaller part to take the pointer (a slab, and not what overflows it) calls
//! [`Wiring::attach`] on that part; [`Wiring::attach_with`] also turns off what it tracks for the
//! flags ([`Attach`]). The key and the press always come with it.
//!
//! How focus shows is the style's, not the wiring's: the wiring turns Rune's default ring off, so
//! a control shows only the focus its style draws, from [`Flags::focused`] or as a ring it sets on
//! the part itself (Phantom's own button).
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{AnyPressHandler, BoolHandler, El, PointerButton, TxHandler, el};

/// The test id of a wired control's keyed element.
#[cfg(test)]
pub const WIRED: &str = "wired";

#[cfg(test)]
thread_local! {
    /// The keys of the wired controls whose press ran, in order.
    pub static PRESSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// What a control is doing now, as the wiring last saw it, for the slot to draw from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// The pointer is over the part that took the wiring.
    pub hovered: bool,
    /// A pointer press is held on it, the pointer still over it.
    pub pressed: bool,
    /// It has the keyboard focus: focus the keyboard gave it, or that shows as if it had
    /// (Rune's focus-visible, as the focus came).
    pub focused: bool,
    /// It's off: it takes no press, but one says why ([`super::Button::on_press_disabled`]).
    pub disabled: bool,
    /// Return presses it wherever the focus is.
    pub is_default: bool,
}

/// What the wiring tracks on the part it's attached to, besides the key and the press, which
/// always come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attach {
    /// The pointer coming and going: [`Flags::hovered`]. Off, it stays false.
    pub hover: bool,
    /// A pointer press held on it: [`Flags::pressed`]. Off, it stays false.
    pub pressed: bool,
}

impl Attach {
    /// Everything: what [`Wiring::attach`] does.
    pub const ALL: Attach = Attach { hover: true, pressed: true };
}

/// Where a control's flags are kept between frames: its local state ([`super::Ui::local`]).
#[derive(Default)]
pub(super) struct Tracked {
    flags: Flags,
    /// The window's last pointer press began on it, so the pointer coming back while it's held
    /// shows it pressed again.
    held: bool,
}

/// A control's behaviour, handed to the slot that draws it, to attach to the part that takes
/// the pointer. It attaches once.
pub struct Wiring {
    key: String,
    /// What assistive technology reads.
    label: String,
    disabled: bool,
    press: Option<TxHandler>,
    when_disabled: Option<TxHandler>,
    first_focus: bool,
    tab_stop: bool,
    default: bool,
    tracked: Rc<RefCell<Tracked>>,
    attached: Cell<bool>,
}

/// What a control's wiring is made of: its builder's ([`super::Button`]).
pub(super) struct Parts {
    pub key: String,
    pub label: String,
    pub disabled: bool,
    pub press: Option<TxHandler>,
    pub when_disabled: Option<TxHandler>,
    pub first_focus: bool,
    pub tab_stop: bool,
    pub default: bool,
}

impl Wiring {
    pub(super) fn new(parts: Parts, tracked: Rc<RefCell<Tracked>>) -> Wiring {
        let Parts { key, label, disabled, press, when_disabled, first_focus, tab_stop, default } = parts;
        Wiring { key, label, disabled, press, when_disabled, first_focus, tab_stop, default, tracked, attached: Cell::new(false) }
    }

    /// The flags the slot draws from this frame.
    pub(super) fn flags(&self) -> Flags {
        let tracked = self.tracked.borrow();
        Flags { disabled: self.disabled, is_default: self.default, ..tracked.flags }
    }

    /// Whether the slot attached it to a part itself.
    pub(super) fn attached(&self) -> bool {
        self.attached.get()
    }

    /// Puts all of Phantom's behaviour on `part`, the part of the control that takes the
    /// pointer; place what it returns where `part` was.
    pub fn attach(&self, part: El) -> El {
        self.attach_with(part, Attach::ALL)
    }

    /// [`Self::attach`], tracking only what `attach` says for the flags.
    pub fn attach_with(&self, part: El, attach: Attach) -> El {
        assert!(!self.attached.replace(true), "a control's wiring attaches to one part");
        let enabled = !self.disabled;
        let mut part = part.role("button").label(self.label.clone());
        part = if enabled { part.focusable(true).disabled(false) } else { part.focusable(false).disabled(true) };
        if let (true, Some(press)) = (enabled, self.press.clone()) {
            let tracked = self.tracked.clone();
            #[cfg(test)]
            let key = self.key.clone();
            part = part.on_press_handler(TxHandler::from_erased(move |state, tx| {
                let mut t = tracked.borrow_mut();
                (t.flags.pressed, t.held) = (false, false);
                drop(t);
                #[cfg(test)]
                PRESSED.with(|p| p.borrow_mut().push(key.clone()));
                press.call(state, tx);
            }));
        }
        if self.tab_stop {
            part = super::tab_stop(part);
        }
        if self.default {
            part = part.default_button();
        }
        if self.first_focus {
            part = part.tab_index(1);
        }
        part = self.track(part, attach);
        // Rune draws its default ring on a control none of whose parts sets a ring or turns it
        // off; this part turns it off, and a ring the style set on the control still draws.
        part = part.child(el().absolute(0.0, 0.0).size(0.0, 0.0).a11y_hidden().no_focus_ring());
        let keyed = el().key(self.key.clone()).child(part);
        // What tests look for to press every wired control.
        #[cfg(test)]
        let keyed = keyed.test_id(WIRED);
        match (self.disabled, self.when_disabled.clone()) {
            (true, Some(why)) => keyed.on_press_handler(why),
            _ => keyed,
        }
    }

    /// The handlers that keep the flags: each one changes them and so draws the control again.
    fn track(&self, part: El, attach: Attach) -> El {
        let focus = self.tracked.clone();
        let mut part = part.chain_on_focus_change_handler(BoolHandler::any(move |focused, tx| {
            focus.borrow_mut().flags.focused = focused && tx.focus_visible()
        }));
        if attach.hover || attach.pressed {
            let hover = self.tracked.clone();
            part = part.chain_on_hover_change_handler(BoolHandler::any(move |inside, tx| {
                let mut t = hover.borrow_mut();
                t.flags.hovered = attach.hover && inside;
                // Pressed only while the pointer is over it; back over it, still held, again.
                t.flags.pressed = attach.pressed && inside && t.held && tx.pressing();
            }));
        }
        if attach.pressed && !self.disabled {
            let down = self.tracked.clone();
            part = part.on_any_press_handler(AnyPressHandler::any(move |button, p, _| {
                let inside = button == PointerButton::Primary && p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h;
                let mut t = down.borrow_mut();
                t.held = inside;
                t.flags.pressed = inside;
            }));
        }
        part
    }
}
