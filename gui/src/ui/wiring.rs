//! A control's wiring ([ADR 0016]): everything Phantom does for a control a style draws itself.
//! The style's slot builds the element, of its own size and shape; the [`Wiring`] it's handed
//! puts Phantom's behaviour on it:
//! - the key tests, scripts and menus find it by;
//! - the press, by pointer, Space and (for the default button and a switch) Return;
//! - focus: a Tab stop, first in the Tab order, the default button;
//! - the press on a dim control that says why it's off;
//! - accessibility: its role ([`Role`]), its name, whether it's off, and a toggle's value;
//! - the [`Flags`] it hands the slot next frame: hovered, pressed, focused.
//!
//! By default Phantom attaches it to the whole element the slot returns. A slot that wants a
//! smaller part to take the pointer (a slab, and not what overflows it) calls
//! [`Wiring::attach`] on that part; [`Wiring::attach_with`] also turns off any of the key, the
//! press and what it tracks for the flags ([`Attach`]). A style that turns off the key or the
//! press puts it on an element of its own: [`Wiring::key`], [`Wiring::press`].
//!
//! The control takes the pointer where its part is and where what the slot drew past it is now
//! ([`Wiring::reach`]): a style keeps the part at the idle shape, so a shape that changes on hover
//! or press never moves the area out from under the pointer.
//!
//! How focus shows is the style's, not the wiring's: the wiring turns Rune's default ring off, so
//! a control shows only the focus its style draws, from [`Flags::focused`] or as a ring it sets on
//! the part itself (Phantom's own button).
//!
//! [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{AnyPressHandler, BoolHandler, El, Key, KeyEvent, KeyHandler, PointerButton, TxHandler, el};

use super::Locals;

/// The test id of a wired control's part, the one that took its wiring.
#[cfg(test)]
pub const WIRED: &str = "wired";

#[cfg(test)]
thread_local! {
    /// The keys of the wired controls whose press ran, in order.
    pub static PRESSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Each wired control's key and flags, as each build handed them to its slot.
    pub static BUILT: RefCell<Vec<(String, Flags)>> = const { RefCell::new(Vec::new()) };
}

/// How long a press with no pointer held on it shows as pressed at least, in seconds: a key, Return
/// on a default button the focus isn't on, or an assistive press. About a quick click's.
pub const TAP: f64 = 0.12;

/// What a control is doing now, as the wiring last saw it, for the slot to draw from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// The pointer is over the part that took the wiring.
    pub hovered: bool,
    /// It's being pressed: a pointer press held on it, the pointer still over it; Space (or
    /// Return, on the default button) held while it has the focus; or, for [`TAP`] seconds, any
    /// press that came with no pointer held on it (a key, Return with the focus elsewhere), even
    /// one that turned the control off.
    pub pressed: bool,
    /// It has the keyboard focus: focus the keyboard gave it, or that shows as if it had
    /// (Rune's focus-visible, as the focus came).
    pub focused: bool,
    /// It's off: it takes no press, but one says why ([`super::Button::on_press_disabled`]).
    pub disabled: bool,
    /// Return presses it wherever the focus is.
    pub is_default: bool,
}

/// What a control is, for assistive technology and the keys that press it. A toggle carries its
/// value, which Phantom keeps: the wiring says it, the slot draws it, a press asks Phantom to flip
/// it ([ADR 0016]).
///
/// [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    /// On or off; Return flips it too, while it has the focus.
    Switch {
        checked: bool,
    },
    Checkbox {
        checked: bool,
    },
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Role::Button => "button",
            Role::Switch { .. } => "switch",
            Role::Checkbox { .. } => "checkbox",
        }
    }

    fn checked(self) -> Option<bool> {
        match self {
            Role::Button => None,
            Role::Switch { checked } | Role::Checkbox { checked } => Some(checked),
        }
    }
}

/// What the wiring puts on the part it's attached to. Each is on in [`Attach::ALL`]; one turned
/// off is the style's to do, or not to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attach {
    /// The control's key, on an element around the part. Off, the style keys an element of its
    /// own around the part with [`Wiring::key`].
    pub key: bool,
    /// The press, by pointer and keyboard, and the dim press that says why it's off. Off, the
    /// style puts [`Wiring::press`] where it wants it: Space presses the focused part's press, so
    /// a style that leaves the part without one presses on Space itself.
    pub press: bool,
    /// The pointer coming and going: [`Flags::hovered`]. Off, it stays false.
    pub hover: bool,
    /// A press held on it, by pointer or key: [`Flags::pressed`]. Off, it stays false.
    pub pressed: bool,
}

impl Attach {
    /// Everything: what [`Wiring::attach`] does.
    pub const ALL: Attach = Attach { key: true, press: true, hover: true, pressed: true };
}

/// Where a control's flags are kept between frames: its local state ([`super::Ui::local`]).
#[derive(Default)]
pub(super) struct Tracked {
    flags: Flags,
    /// The window's last pointer press began on it, so the pointer coming back while it's held
    /// shows it pressed again.
    held: bool,
    /// The pointer is over the part or what reaches past it ([`Wiring::reach`]), whatever the
    /// hover flag tracks.
    over: bool,
    /// Space (or Return) went down on it while it had the focus, and hasn't come up.
    key: bool,
    /// A press with no hold of its own shows as pressed until then, on the window's clock.
    tap_until: f64,
}

/// A control's behaviour, handed to the slot that draws it, to attach to the part that takes
/// the pointer. It attaches once.
pub struct Wiring {
    key: String,
    role: Role,
    /// What assistive technology reads.
    label: String,
    disabled: bool,
    press: Option<TxHandler>,
    when_disabled: Option<TxHandler>,
    first_focus: bool,
    tab_stop: bool,
    default: bool,
    tracked: Rc<RefCell<Tracked>>,
    /// The window's clock, for a tap's press.
    locals: Locals,
    attached: Cell<bool>,
    /// The press goes on the part ([`Attach::press`]), and so on what reaches past it.
    press_attached: Rc<Cell<bool>>,
}

/// What a control's wiring is made of: its builder's ([`super::Button`]).
pub(super) struct Parts {
    pub key: String,
    pub role: Role,
    pub label: String,
    pub disabled: bool,
    pub press: Option<TxHandler>,
    pub when_disabled: Option<TxHandler>,
    pub first_focus: bool,
    pub tab_stop: bool,
    pub default: bool,
}

/// Whether `ev` is a key that presses a focused control: Space, or Return on one it `returns` (the
/// default button, a switch).
fn presses(ev: &KeyEvent, returns: bool) -> bool {
    match &ev.key {
        Key::Text(t) => t == " ",
        Key::Enter => returns,
        _ => false,
    }
}

impl Wiring {
    pub(super) fn new(parts: Parts, tracked: Rc<RefCell<Tracked>>, locals: Locals) -> Wiring {
        let Parts { key, role, label, disabled, press, when_disabled, first_focus, tab_stop, default } = parts;
        Wiring {
            key,
            role,
            label,
            disabled,
            press,
            when_disabled,
            first_focus,
            tab_stop,
            default,
            tracked,
            locals,
            attached: Cell::new(false),
            press_attached: Rc::new(Cell::new(true)),
        }
    }

    /// The flags the slot draws from this frame.
    pub(super) fn flags(&self) -> Flags {
        let mut tracked = self.tracked.borrow_mut();
        if self.disabled {
            // Off, it takes no key; one held as it went off is let go.
            tracked.key = false;
        }
        let tapped = self.locals.now() < tracked.tap_until;
        if tapped {
            self.locals.keep_drawing();
        }
        let pressed = tracked.flags.pressed || tracked.key || tapped;
        Flags { disabled: self.disabled, is_default: self.default, pressed, ..tracked.flags }
    }

    /// Whether the slot attached it to a part itself.
    pub(super) fn attached(&self) -> bool {
        self.attached.get()
    }

    /// The control's key, for a style that turned off [`Attach::key`] to key an element of its
    /// own with, around the part that took the wiring.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The press, for a style that turned off [`Attach::press`]: what a press on the control
    /// does, or, while it's off, the press that says why. `None` for a control with neither.
    pub fn press(&self) -> Option<TxHandler> {
        if self.disabled {
            return self.when_disabled.clone();
        }
        let press = self.press.clone()?;
        let tracked = self.tracked.clone();
        let locals = self.locals.clone();
        #[cfg(test)]
        let key = self.key.clone();
        Some(TxHandler::from_erased(move |state, tx| {
            let mut t = tracked.borrow_mut();
            // A press with no pointer held on it (Space, Return, an assistive press) shows for a
            // tap at least, the key held or not: a press that turns the control off lets the key
            // go at once, and would show nothing.
            if !t.held {
                t.tap_until = locals.now() + TAP;
            }
            (t.flags.pressed, t.held) = (false, false);
            drop(t);
            #[cfg(test)]
            PRESSED.with(|p| p.borrow_mut().push(key.clone()));
            press.call(state, tx);
        }))
    }

    /// Makes `el`, drawn inside the part that took the wiring and past its shape (a slab swollen
    /// on hover), take the pointer for the control too: over it, the control is hovered, and a
    /// press on it is the control's, and focuses it as one on the part does. So the control takes
    /// the pointer wherever its part is or `el` is: a style keeps the part at the control's idle
    /// shape and gives `el` the shape it shows now, and the area never shrinks from under a
    /// pointer that was in it ([ADR 0016]).
    ///
    /// [ADR 0016]: ../../../docs/adr/0016-styles-build-input-blocks.md
    #[cfg_attr(not(any(test, debug_assertions)), allow(dead_code, reason = "Phantom Thieves' alone so far, begun in debug builds only"))]
    pub fn reach(&self, el: El) -> El {
        // A handler makes it an element the pointer lands on, and its hover the part's.
        let el = el.chain_on_hover_change_handler(BoolHandler::any(|_, _| {}));
        let Some(press) = self.press().filter(|_| !self.disabled) else { return el };
        // Rune focuses only a focusable element it presses, and this isn't one: the control takes
        // the focus as the press goes down, as a press on its part gives it.
        let (tracked, key) = (self.tracked.clone(), self.key.clone());
        let el = el.on_any_press_handler(AnyPressHandler::any(move |button, _, tx| {
            if button == PointerButton::Primary && tracked.borrow().over {
                tx.focus(key.clone(), false);
            }
        }));
        let on = self.press_attached.clone();
        // As the part does: with the press turned off, the style puts it.
        el.on_press_handler(TxHandler::from_erased(move |state, tx| {
            if on.get() {
                press.call(state, tx);
            }
        }))
    }

    /// Return presses it while it has the focus: the default button (wherever the focus is), a
    /// switch.
    fn returns(&self) -> bool {
        self.default || matches!(self.role, Role::Switch { .. })
    }

    /// Puts all of Phantom's behaviour on `part`, the part of the control that takes the
    /// pointer; place what it returns where `part` was.
    pub fn attach(&self, part: El) -> El {
        self.attach_with(part, Attach::ALL)
    }

    /// [`Self::attach`], with only what `attach` says.
    pub fn attach_with(&self, part: El, attach: Attach) -> El {
        assert!(!self.attached.replace(true), "a control's wiring attaches to one part");
        self.press_attached.set(attach.press);
        let enabled = !self.disabled;
        let mut part = part.role(self.role.name()).label(self.label.clone());
        if let Some(checked) = self.role.checked() {
            part = part.checked(checked);
        }
        part = if enabled { part.focusable(true).disabled(false) } else { part.focusable(false).disabled(true) };
        if enabled && matches!(self.role, Role::Switch { .. }) {
            part = part.press_on_return();
        }
        if let (true, true, Some(press)) = (attach.press, enabled, self.press()) {
            part = part.on_press_handler(press);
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
        // What tests look for to press every wired control.
        #[cfg(test)]
        let part = part.test_id(WIRED);
        // A dim control's press that says why goes on an element around it: the part, off,
        // takes none.
        let why = self.when_disabled.clone().filter(|_| attach.press && self.disabled);
        match (attach.key, why) {
            (true, why) => {
                let keyed = el().key(self.key.clone()).child(part);
                match why {
                    Some(why) => keyed.on_press_handler(why),
                    None => keyed,
                }
            }
            (false, Some(why)) => el().child(part).on_press_handler(why),
            (false, None) => part,
        }
    }

    /// The handlers that keep the flags: each one changes them and so draws the control again.
    fn track(&self, part: El, attach: Attach) -> El {
        let focus = self.tracked.clone();
        let mut part = part.chain_on_focus_change_handler(BoolHandler::any(move |focused, tx| {
            let mut t = focus.borrow_mut();
            t.flags.focused = focused && tx.focus_visible();
            // A key held as the focus leaves never comes up here.
            t.key &= focused;
        }));
        // Over the part, or over what reaches past it: Rune hovers an element while the pointer
        // is over it or over a descendant that takes the pointer.
        let hover = self.tracked.clone();
        part = part.chain_on_hover_change_handler(BoolHandler::any(move |inside, tx| {
            let mut t = hover.borrow_mut();
            t.over = inside;
            t.flags.hovered = attach.hover && inside;
            // Pressed only while the pointer is over it; back over it, still held, again.
            t.flags.pressed = attach.pressed && inside && t.held && tx.pressing();
        }));
        if attach.pressed && !self.disabled {
            let down = self.tracked.clone();
            // Rune tells every observer of every press, wherever it lands.
            part = part.on_any_press_handler(AnyPressHandler::any(move |button, p, _| {
                let mut t = down.borrow_mut();
                let inside = button == PointerButton::Primary && (t.over || (p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h));
                t.held = inside;
                t.flags.pressed = inside;
            }));
            // A key press shows as a pointer press does: down while the key is. Rune presses on
            // the key going down, after these see it; they never take the key. A preview, as
            // `on_key` would make the part a Tab stop and focus it on a click.
            let default = self.returns();
            let key_down = self.tracked.clone();
            part = part.chain_on_key_preview_handler(KeyHandler::any(move |ev, tx| {
                if presses(ev, default) && !tx.key_repeat() {
                    key_down.borrow_mut().key = true;
                }
                false
            }));
            let key_up = self.tracked.clone();
            // Taken only when it lets the control go, so the control is drawn again.
            part = part.chain_on_key_up_handler(KeyHandler::any(move |ev, _| {
                presses(ev, default) && std::mem::take(&mut key_up.borrow_mut().key)
            }));
        }
        part
    }
}
