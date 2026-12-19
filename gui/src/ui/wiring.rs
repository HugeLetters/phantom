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
//! [`Wiring::attach`] on that part; [`Wiring::attach_with`] also turns off any of the key, the
//! press and what it tracks for the flags ([`Attach`]). A style that turns off the key or the
//! press puts it on an element of its own: [`Wiring::key`], [`Wiring::press`].
//!
//! A style may also build a control out of a UI-kit component that has handlers of its own
//! (rune-kit's `Switch`, button, checkbox, text input), a *kit component*: it takes the control's
//! press and change from [`Wiring::on_press`] and [`Wiring::on_change`], reads the state from
//! [`Wiring::flags`], and puts the finished element in place with [`Wiring::hand_over`]. The kit
//! draws hover, press and focus itself, so Phantom attaches nothing: a control is wired by
//! attaching or by hand-out, never both ([`Claim`]).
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

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{AnyPressHandler, BoolHandler, El, Key, KeyEvent, KeyHandler, PointerButton, Tx, TxHandler, el};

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

/// How long a press with no hold of its own shows as pressed, in seconds: Return on a default
/// button the focus isn't on, or an assistive press. About a quick click's.
pub const TAP: f64 = 0.12;

/// A handler of a control's builder, as it was written: `Rc<dyn Fn(&mut S, &mut Tx)>` for the
/// state type `S` of the window it's built in, kept apart from its type so a kit component, whose
/// builders take closures of `S`, gets it back ([`Wiring::on_press`]).
pub(super) type Handler = Rc<dyn Any>;

/// What a kit component's builder is given: a function of the window's state `S`.
type Act<S> = Rc<dyn Fn(&mut S, &mut Tx)>;

/// A [`Handler`] of `f`.
pub(super) fn handler<S: 'static>(f: impl Fn(&mut S, &mut Tx) + 'static) -> Handler {
    Rc::new(Rc::new(f) as Act<S>)
}

/// `handler` as a function of `S`.
fn lift<S: 'static>(handler: &Handler) -> Act<S> {
    handler
        .downcast_ref::<Act<S>>()
        .unwrap_or_else(|| panic!("the kit component's state is {}, not the one the control's handler was written for", std::any::type_name::<S>()))
        .clone()
}

/// Who owns the control's behaviour: a control is wired one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// Not yet.
    Open,
    /// Phantom's wiring is on a part ([`Wiring::attach`]): it owns the press and the focus.
    Attached,
    /// A kit component owns them, and was given its parts ([`Wiring::on_press`]).
    Kit,
}

/// What a control is doing now, as the wiring last saw it, for the slot to draw from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    /// The pointer is over the part that took the wiring.
    pub hovered: bool,
    /// It's being pressed: a pointer press held on it, the pointer still over it; Space (or
    /// Return, on the default button) held while it has the focus; or, for [`TAP`] seconds, a
    /// press that came with no hold (Return with the focus elsewhere).
    pub pressed: bool,
    /// It has the keyboard focus: focus the keyboard gave it, or that shows as if it had
    /// (Rune's focus-visible, as the focus came).
    pub focused: bool,
    /// It's off: it takes no press, but one says why ([`super::Button::on_press_disabled`]).
    pub disabled: bool,
    /// Return presses it wherever the focus is.
    pub is_default: bool,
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
    claim: Cell<Claim>,
    /// The kit component's press and change handlers, as the builder was given them.
    kit_press: Option<Handler>,
    #[cfg_attr(not(test), allow(dead_code, reason = "no control with a value is built yet"))]
    kit_change: Option<Handler>,
    /// Each was handed out.
    press_out: Cell<bool>,
    #[cfg_attr(not(test), allow(dead_code, reason = "no control with a value is built yet"))]
    change_out: Cell<bool>,
    /// The kit component's element was put in place ([`Wiring::hand_over`]).
    placed: Cell<bool>,
    /// The press goes on the part ([`Attach::press`]), and so on what reaches past it.
    press_attached: Rc<Cell<bool>>,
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
    /// The press as the builder was given it, for a kit component ([`Wiring::on_press`]).
    pub kit_press: Option<Handler>,
    /// The change of a control that has a value, likewise ([`Wiring::on_change`]).
    pub kit_change: Option<Handler>,
}

/// Whether `ev` is a key that presses a focused control: Space, or Return on the default button.
fn presses(ev: &KeyEvent, default: bool) -> bool {
    match &ev.key {
        Key::Text(t) => t == " ",
        Key::Enter => default,
        _ => false,
    }
}

impl Wiring {
    pub(super) fn new(parts: Parts, tracked: Rc<RefCell<Tracked>>, locals: Locals) -> Wiring {
        let Parts { key, label, disabled, press, when_disabled, first_focus, tab_stop, default, kit_press, kit_change } = parts;
        Wiring {
            key,
            label,
            disabled,
            press,
            when_disabled,
            first_focus,
            tab_stop,
            default,
            tracked,
            locals,
            claim: Cell::new(Claim::Open),
            kit_press,
            kit_change,
            press_out: Cell::new(false),
            change_out: Cell::new(false),
            placed: Cell::new(false),
            press_attached: Rc::new(Cell::new(true)),
        }
    }

    /// The flags the slot draws from this frame. Of a control handed to a kit component only
    /// `disabled` and `is_default` are kept: the kit draws hover, press and focus itself.
    pub fn flags(&self) -> Flags {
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

    /// Whether the slot wired it itself, by attaching it or handing it to a kit component.
    pub(super) fn claimed(&self) -> bool {
        self.claim.get() != Claim::Open
    }

    /// Takes the control for `to`; refused if the other way has it.
    fn claim(&self, to: Claim) {
        match (self.claim.get(), to) {
            (Claim::Open, _) | (Claim::Kit, Claim::Kit) => self.claim.set(to),
            (Claim::Attached, Claim::Attached) => panic!("a control's wiring attaches to one part"),
            _ => panic!(
                "control {}: attached to a part and handed to a kit component, it would have two press handlers and two focus owners",
                self.key
            ),
        }
    }

    /// The press, for a kit component that has a handler of its own for it (`Switch`'s
    /// `on_toggle_tx`, a button's `on_press_tx`): `Switch::new(on).on_toggle_tx(wiring.on_press())`.
    /// `S` is the window's state, as the control's builder was written for. Off, or a control with
    /// no press, it does nothing: the kit takes no press either. The control is the kit's from
    /// here on: it can't be attached, and it has one press.
    #[cfg_attr(not(test), allow(dead_code, reason = "no style that ships builds a control from a kit component yet"))]
    pub fn on_press<S: 'static>(&self) -> impl Fn(&mut S, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.press_out.replace(true), "control {}: its press is handed out once", self.key);
        let press = self.kit_press.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        #[cfg(test)]
        let key = self.key.clone();
        move |state, tx| {
            if let Some(press) = &press {
                #[cfg(test)]
                PRESSED.with(|p| p.borrow_mut().push(key.clone()));
                press(state, tx);
            }
        }
    }

    /// [`Self::on_press`] for the changes of a value (a text input's `on_change`, a slider's).
    #[cfg_attr(not(test), allow(dead_code, reason = "no style that ships builds a control from a kit component yet"))]
    pub fn on_change<S: 'static>(&self) -> impl Fn(&mut S, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.change_out.replace(true), "control {}: its change is handed out once", self.key);
        let change = self.kit_change.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        move |state, tx| {
            if let Some(change) = &change {
                change(state, tx);
            }
        }
    }

    /// Puts a kit component's finished element `built` in place: it takes the control's key, and
    /// its place in the Tab order and as the default button. The kit gave it the role, the name,
    /// the focus and the press. Once.
    #[cfg_attr(not(test), allow(dead_code, reason = "no style that ships builds a control from a kit component yet"))]
    pub fn hand_over(&self, built: El) -> El {
        self.claim(Claim::Kit);
        assert!(!self.placed.replace(true), "control {}: a kit component is put in place once", self.key);
        let mut part = built.key(self.key.clone());
        if self.tab_stop {
            part = super::tab_stop(part);
        }
        if self.default {
            part = part.default_button();
        }
        if self.first_focus {
            part = part.tab_index(1);
        }
        #[cfg(test)]
        let part = part.test_id(WIRED);
        part
    }

    /// Whether a kit component took the control but wasn't put in place ([`Self::hand_over`]).
    pub(super) fn left_in_hand(&self) -> bool {
        self.claim.get() == Claim::Kit && !self.placed.get()
    }

    /// The control's key, for a style that turned off [`Attach::key`] to key an element of its
    /// own with, around the part that took the wiring.
    #[cfg_attr(not(test), allow(dead_code, reason = "no style that ships keys an element of its own yet"))]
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
            // A press with no hold of its own (Return on the default button from elsewhere, an
            // assistive press) still shows, briefly.
            if !t.held && !t.key {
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

    /// Puts all of Phantom's behaviour on `part`, the part of the control that takes the
    /// pointer; place what it returns where `part` was.
    pub fn attach(&self, part: El) -> El {
        self.attach_with(part, Attach::ALL)
    }

    /// [`Self::attach`], with only what `attach` says.
    pub fn attach_with(&self, part: El, attach: Attach) -> El {
        self.claim(Claim::Attached);
        self.press_attached.set(attach.press);
        let enabled = !self.disabled;
        let mut part = part.role("button").label(self.label.clone());
        part = if enabled { part.focusable(true).disabled(false) } else { part.focusable(false).disabled(true) };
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
            let default = self.default;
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
