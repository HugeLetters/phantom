//! A control's wiring ([ADR 0016]): everything Phantom does for a control a style draws itself.
//! The style's slot builds the element, of its own size and shape; the [`Wiring`] it's handed
//! puts Phantom's behaviour on it:
//! - the key tests, scripts and menus find it by;
//! - the press, by pointer, Space and (for the default button and a switch) Return;
//! - focus: a Tab stop or none (a table row's own button), first in the Tab order, the default button;
//! - the press on a dim control that says why it's off;
//! - accessibility: its role ([`Part::role`]), its name, whether it's off, and a toggle's value. Nothing the style
//!   draws in it or round it is heard;
//! - the [`Flags`] it hands the slot next frame: hovered, pressed, focused.
//!
//! By default Phantom attaches it to the whole element the slot returns. A slot that wants a
//! smaller part to take the pointer (a slab, and not what overflows it) calls
//! [`Wiring::attach`] on that part; [`Wiring::attach_with`] also turns off any of the key, the
//! press and what it tracks for the flags ([`Attach`]). A style that turns off the key or the
//! press puts it on an element of its own: [`Wiring::key`], [`Wiring::press`].
//!
//! A style may also build a control out of a UI-kit component that has handlers of its own
//! (rune-kit's `Switch`, button, checkbox, text input), a *kit component*: it takes the handler
//! its part's wiring gives it (a button's [`ButtonWiring::on_press`]), reads the state from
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
//! Each kind of control (a kit part: the button, the toggle, the field, the list row's highlight)
//! has a wiring of its own, `Wiring<P>` for its part `P` ([`ButtonWiring`]): the core above is
//! every part's, and what only one part has (a toggle's value, a field's text) is on its wiring
//! alone, so a slot can't reach another part's handlers.
//!
//! [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rune::{AnyPressHandler, BoolHandler, El, Key, KeyEvent, KeyHandler, PointerButton, TextEdit, Tx, TxHandler, el};

use super::{Locals, ToggleKind};

/// The test id of a wired control's part, the one that took its wiring: a screen reader hears it
/// ([`heard`](super::heard)), and none of what's drawn in it.
pub const WIRED: &str = "wired";

#[cfg(feature = "harness")]
thread_local! {
    /// The keys of the wired controls whose press ran, in order.
    pub static PRESSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// Each wired control's key and flags, as each build handed them to its slot.
    pub static BUILT: RefCell<Vec<(String, Flags)>> = const { RefCell::new(Vec::new()) };
}

/// How long a press with no pointer held on it shows as pressed at least, in seconds: a key, Return
/// on a default button the focus isn't on, or an assistive press. About a quick click's.
pub const TAP: f64 = 0.12;

/// A handler of a control's builder, as it was written: `Rc<dyn Fn(&mut S, &mut Tx)>` for the
/// state type `S` of the window it's built in, kept apart from its type so a kit component, whose
/// builders take closures of `S`, gets it back ([`ButtonWiring::on_press`]).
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
        .unwrap_or_else(|| {
            panic!("the kit component's state is {}, not the one the control's handler was written for", std::any::type_name::<S>())
        })
        .clone()
}

/// Who owns the control's behaviour: a control is wired one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Claim {
    /// Not yet.
    Open,
    /// Phantom's wiring is on a part ([`Wiring::attach`]): it owns the press and the focus.
    Attached,
    /// A kit component owns them, and was given its parts ([`ButtonWiring::on_press`]).
    Kit,
}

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

/// The question of a button that asks before it acts ([`super::Button::asks_first`]).
#[derive(Clone)]
pub(super) struct Question {
    /// What the button asks now, its local state ([`Asked`]).
    pub asked: Rc<RefCell<Asked>>,
    /// What it asks: the second press does this, and to what.
    pub words: String,
}

/// The question a button is asking, if it is. A button whose key has come to stand for another thing (the next theme in the
/// list) asks another question, so it isn't asking this one. With it, when the button was last pressed, on the window's clock.
#[derive(Default)]
pub(super) struct Asked(Option<String>, f64);

impl Question {
    pub(super) fn asking(&self) -> bool {
        self.asked.borrow().0.as_ref() == Some(&self.words)
    }

    /// Whether it was asking.
    pub(super) fn put_back(&self) -> bool {
        let asking = self.asking();
        self.asked.borrow_mut().0 = None;
        asking
    }

    /// Whether a press on the button `key` acts, answering the question; else it may be the one that asks it.
    fn answered(&self, key: &str, tx: &mut Tx) -> bool {
        if tx.key_repeat() {
            return false;
        }
        let last = std::mem::replace(&mut self.asked.borrow_mut().1, tx.clock());
        if self.asking() {
            // The second click of a double-click belongs to the first. Rune counts the clicks of one element: on a reach that
            // came with the hover ([`Wiring::reach`]) the second is a first one, close on the button's last press.
            let again = tx.press_clicks() > 1 || (tx.press_clicks() == 1 && tx.clock() - last < tx.double_click_interval());
            return !again && self.put_back();
        }
        self.asked.borrow_mut().0 = Some(self.words.clone());
        tx.announce(self.words.clone(), rune::LiveRegion::Polite);
        // An assistive press leaves the focus where it was, and it's the focus leaving that puts it back.
        tx.focus(key.to_owned(), tx.by_keys());
        false
    }
}

/// A kind of control, a kit part, as its wiring sees it: what's its alone ([`Wiring`]).
pub trait Part {
    /// What assistive technology calls it.
    fn role(&self) -> &'static str;

    /// Its value, for assistive technology: a toggle's, on or off.
    fn checked(&self) -> Option<bool> {
        None
    }

    /// For a control that opens a list (a dropdown): whether it's open, and the value shown,
    /// which assistive technology reads with its name.
    fn dropdown(&self) -> Option<(bool, &str)> {
        None
    }

    /// Return presses it too while it has the focus (a switch).
    fn returns(&self) -> bool {
        false
    }

    /// The key of what takes the focus as a pointer's press goes down on it, where that isn't the
    /// control itself (a choice's option).
    fn focuses(&self) -> Option<&str> {
        None
    }

    /// Puts the part's own behaviour on `part` in place of the control's (its key, role, focus and
    /// press), as `attach` says: `Ok` with what to place, or `Err(part)` for the core to wire it as
    /// a control. A highlight's content keeps the screen's key, role and focus (a list's row is no
    /// control of its own), so it attaches its own.
    fn attach(_: &Wiring<Self>, part: El, _: Attach) -> Result<El, El>
    where
        Self: Sized,
    {
        Err(part)
    }
}

/// The button's part: its press, for a kit component ([`ButtonWiring::on_press`]).
pub struct Press {
    /// The press as the builder was given it.
    kit: Option<Handler>,
    /// It was handed out.
    out: Cell<bool>,
    /// For a button that opens a list ([`Part::dropdown`]).
    dropdown: Option<(bool, String)>,
}

impl Press {
    pub(super) fn new(kit: Option<Handler>, dropdown: Option<(bool, String)>) -> Press {
        Press { kit, out: Cell::new(false), dropdown }
    }
}

impl Part for Press {
    fn role(&self) -> &'static str {
        if self.dropdown.is_some() { "combobox" } else { "button" }
    }

    fn dropdown(&self) -> Option<(bool, &str)> {
        self.dropdown.as_ref().map(|(open, value)| (*open, value.as_str()))
    }
}

/// A button's wiring: the core, and the button's own.
pub type ButtonWiring = Wiring<Press>;

/// A toggle's part: its value, which Phantom keeps, and what sets it ([`ToggleWiring::on_toggle`]).
/// A toggle carries its value: the wiring says it, the slot draws it, a press asks Phantom to flip
/// it ([ADR 0016]).
///
/// [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md
pub struct Flip {
    kind: ToggleKind,
    checked: bool,
    /// The flip as the builder was given it.
    kit: Option<Handler>,
    /// It was handed out.
    out: Cell<bool>,
}

impl Flip {
    pub(super) fn new(kind: ToggleKind, checked: bool, kit: Option<Handler>) -> Flip {
        Flip { kind, checked, kit, out: Cell::new(false) }
    }
}

impl Part for Flip {
    fn role(&self) -> &'static str {
        match self.kind {
            ToggleKind::Switch => "switch",
            ToggleKind::Checkbox => "checkbox",
        }
    }

    fn checked(&self) -> Option<bool> {
        Some(self.checked)
    }

    /// On or off, a switch flips on Return too, while it has the focus.
    fn returns(&self) -> bool {
        self.kind == ToggleKind::Switch
    }
}

/// A toggle's wiring: the core, its value, and what sets it.
pub type ToggleWiring = Wiring<Flip>;

/// A text field's part: its text, which Phantom keeps, and what changes and submits it, for a kit
/// component ([`FieldWiring::on_change`], [`FieldWiring::on_submit`]). Phantom attaches nothing to
/// a field: its editor takes the focus and the keys.
pub struct Text {
    value: String,
    /// Where the builder keeps the text in the window's state: a [`Handler`] of an [`Edit`].
    edit: Option<Handler>,
    /// What runs after the text changes, and on Return, as the builder was given them.
    change: Option<Handler>,
    submit: Option<Handler>,
    /// Each was handed out.
    change_out: Cell<bool>,
    submit_out: Cell<bool>,
}

/// Where a field's text lives in the window's state `S`.
pub(super) type Edit<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;

impl Text {
    pub(super) fn new(value: String, edit: Option<Handler>, change: Option<Handler>, submit: Option<Handler>) -> Text {
        Text { value, edit, change, submit, change_out: Cell::new(false), submit_out: Cell::new(false) }
    }
}

impl Part for Text {
    fn role(&self) -> &'static str {
        "textbox"
    }
}

/// A text field's wiring: the core, its text, and what changes and submits it.
pub type FieldWiring = Wiring<Text>;

/// A control's behaviour, handed to the slot that draws it, to attach to the part that takes
/// the pointer. It attaches once. The core is every part's; `P` is what's the part's alone.
pub struct Wiring<P> {
    part: P,
    key: String,
    /// What assistive technology reads.
    label: String,
    disabled: bool,
    press: Option<TxHandler>,
    when_disabled: Option<TxHandler>,
    takes_focus: bool,
    first_focus: bool,
    tab_stop: bool,
    default: bool,
    /// What the screen adds to the part ([`super::Button::on_part`]), put on as it's attached.
    on_part: RefCell<Option<OnPart>>,
    tracked: Rc<RefCell<Tracked>>,
    /// The window's clock, for a tap's press.
    locals: Locals,
    claim: Cell<Claim>,
    /// The kit component's element was put in place ([`Wiring::hand_over`]).
    placed: Cell<bool>,
    /// The press goes on the part ([`Attach::press`]), and so on what reaches past it.
    press_attached: Rc<Cell<bool>>,
    /// What the style draws is inside a label, which is the control ([`Self::attach_label`]).
    pub(super) labelled: bool,
    /// It asks before it acts, so a press may only ask.
    pub(super) question: Option<Question>,
}

/// What every control's wiring is made of, past its part: its builder's ([`super::Button`]).
pub(super) struct Parts {
    pub key: String,
    pub label: String,
    pub disabled: bool,
    pub press: Option<TxHandler>,
    pub when_disabled: Option<TxHandler>,
    /// It takes the keyboard focus. Else only the pointer (and assistive technology) press it.
    pub takes_focus: bool,
    pub first_focus: bool,
    pub tab_stop: bool,
    pub default: bool,
    pub on_part: Option<OnPart>,
}

/// What a screen adds to a control's part.
pub(super) type OnPart = Box<dyn FnOnce(El) -> El>;

/// Whether `ev` is a key that presses a focused control: Space, or Return on one it `returns` (the
/// default button, a switch).
fn presses(ev: &KeyEvent, returns: bool) -> bool {
    match &ev.key {
        Key::Text(t) => t == " ",
        Key::Enter => returns,
        _ => false,
    }
}

/// Whether the pointer is over the element it's told to.
fn within(p: rune::PointerEvent) -> bool {
    p.x >= 0.0 && p.y >= 0.0 && p.x <= p.w && p.y <= p.h
}

impl<P: Part> Wiring<P> {
    pub(super) fn new(part: P, parts: Parts, tracked: Rc<RefCell<Tracked>>, locals: Locals) -> Wiring<P> {
        let Parts { key, label, disabled, press, when_disabled, takes_focus, first_focus, tab_stop, default, on_part } = parts;
        Wiring {
            part,
            key,
            label,
            disabled,
            press,
            when_disabled,
            takes_focus,
            first_focus,
            tab_stop,
            default,
            on_part: RefCell::new(on_part),
            tracked,
            locals,
            claim: Cell::new(Claim::Open),
            placed: Cell::new(false),
            press_attached: Rc::new(Cell::new(true)),
            labelled: false,
            question: None,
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

    /// What's the part's alone.
    pub(super) fn part(&self) -> &P {
        &self.part
    }

    /// Takes the control for `to`; refused if the other way has it.
    pub(super) fn claim(&self, to: Claim) {
        match (self.claim.get(), to) {
            (Claim::Open, _) | (Claim::Kit, Claim::Kit) => self.claim.set(to),
            (Claim::Attached, Claim::Attached) => panic!("a control's wiring attaches to one part"),
            _ => panic!(
                "control {}: attached to a part and handed to a kit component, it would have two press handlers and two focus owners",
                self.key
            ),
        }
    }

    /// Puts a kit component's finished element `built` in place: it takes the control's key, its name,
    /// and its place in the Tab order and as the default button. The kit gave it the role, the focus and the press. Once.
    pub fn hand_over(&self, built: El) -> El {
        self.claim(Claim::Kit);
        assert!(!self.placed.replace(true), "control {}: a kit component is put in place once", self.key);
        if self.labelled {
            return self.in_label(self.focused_by_press(built));
        }
        let part = built.key(self.key.clone());
        // A field's name is on its editor.
        let part = if self.part.role() == "textbox" { part } else { part.label(self.label.clone()) };
        let mut part = self.added(self.says_dropdown(part));
        if !self.takes_focus {
            part = part.focusable(false);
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
        if let Some(question) = self.question.clone() {
            part = part.on_any_press_handler(AnyPressHandler::any(move |_, p, _| {
                if !within(p) {
                    question.put_back();
                }
            }));
            part = self.put_back_by_keys(part.chain_on_focus_change_handler(self.heard_focus()));
        }
        part.test_id(WIRED)
    }

    /// `part` with what the screen adds to it.
    fn added(&self, part: El) -> El {
        match self.on_part.borrow_mut().take() {
            Some(add) => add(part),
            None => part,
        }
    }

    /// `el`, a control that opens a list, with its value and whether the list is open.
    fn says_dropdown(&self, el: El) -> El {
        match self.part.dropdown() {
            Some((open, value)) => el.a11y_value(value.to_owned()).expanded(open),
            None => el,
        }
    }

    /// Whether a kit component took the control but wasn't put in place ([`Self::hand_over`]).
    pub(super) fn left_in_hand(&self) -> bool {
        self.claim.get() == Claim::Kit && !self.placed.get()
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
        #[cfg(feature = "harness")]
        let pressed = self.key.clone();
        let (question, key) = (self.question.clone(), self.key.clone());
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
            #[cfg(feature = "harness")]
            PRESSED.with(|p| p.borrow_mut().push(pressed.clone()));
            if question.as_ref().is_none_or(|q| q.answered(&key, tx)) {
                press.call(state, tx);
            }
        }))
    }

    /// What's read out for it.
    pub(super) fn label(&self) -> &str {
        &self.label
    }

    /// `el` takes the control's focus: whether it's on, a Tab stop, first in the Tab order. In a
    /// choice, the `chosen` option alone is that.
    pub(super) fn focusable(&self, el: El, chosen: bool) -> El {
        let mut el = el.focusable(self.takes_focus && !self.disabled).disabled(self.disabled);
        if self.tab_stop {
            el = super::tab_stop(el);
        }
        if self.first_focus && chosen {
            el = el.tab_index(1);
        }
        el
    }

    /// `el` gives the control the focus as a press goes down on it, for an `el` Rune focuses nothing
    /// for.
    pub(super) fn focused_by_press(&self, el: El) -> El {
        let tracked = self.tracked.clone();
        let key = self.part.focuses().unwrap_or(&self.key).to_owned();
        el.on_any_press_handler(AnyPressHandler::any(move |button, _, tx| {
            if button == PointerButton::Primary && tracked.borrow().over {
                tx.focus(key.clone(), false);
            }
        }))
    }

    /// Makes `el`, drawn inside the part that took the wiring and past its shape (a slab swollen
    /// on hover), take the pointer for the control too: over it, the control is hovered, and a
    /// press on it is the control's, and focuses it as one on the part does. So the control takes
    /// the pointer wherever its part is or `el` is: a style keeps the part at the control's idle
    /// shape and gives `el` the shape it shows now, and the area never shrinks from under a
    /// pointer that was in it ([ADR 0016]).
    ///
    /// [ADR 0016]: ../../docs/adr/0016-styles-build-input-blocks.md
    pub fn reach(&self, el: El) -> El {
        // A handler makes it an element the pointer lands on, and its hover the part's.
        let el = el.chain_on_hover_change_handler(BoolHandler::any(|_, _| {}));
        let Some(press) = self.press().filter(|_| !self.disabled) else { return el };
        // Rune focuses only a focusable element it presses, and this isn't one: the control takes
        // the focus as the press goes down, as a press on its part gives it.
        let el = self.focused_by_press(el);
        // Nor may the press take the focus from it on the way, which would put back what it asks.
        let el = el.preserve_focus_on_press(self.question.is_some());
        let on = self.press_attached.clone();
        // As the part does: with the press turned off, the style puts it.
        el.on_press(TxHandler::from_erased(move |state, tx| {
            if on.get() {
                press.call(state, tx);
            }
        }))
    }

    /// Return presses it while it has the focus: the default button (wherever the focus is), a
    /// switch.
    fn returns(&self) -> bool {
        self.default || self.part.returns()
    }

    /// Puts all of Phantom's behaviour on `part`, the part of the control that takes the
    /// pointer; place what it returns where `part` was.
    pub fn attach(&self, part: El) -> El {
        self.attach_with(part, Attach::ALL)
    }

    /// [`Self::attach`], with only what `attach` says.
    pub fn attach_with(&self, part: El, attach: Attach) -> El {
        self.claim(Claim::Attached);
        if self.labelled { self.in_label(part) } else { self.put_on(part, attach) }
    }

    /// The part of a labelled control the style picked: only what's read out for it, since `label` round it takes
    /// everything else ([`Self::attach_label`]).
    fn in_label(&self, part: El) -> El {
        let part = part.focusable(false);
        if self.label.is_empty() { part.a11y_hidden() } else { part.role("text").label(self.label.clone()).test_id(WIRED) }
    }

    /// Makes `label`, with the control as its style drew it inside, the control: it takes the pointer, the press and
    /// the focus for all of it, and its name is what's written in it.
    pub(super) fn attach_label(&self, label: El) -> El {
        self.put_on(label, Attach::ALL)
    }

    fn put_on(&self, part: El, attach: Attach) -> El {
        let part = match P::attach(self, part, attach) {
            Ok(done) => return done,
            Err(part) => part,
        };
        self.press_attached.set(attach.press);
        let enabled = !self.disabled;
        let mut part = super::heard::wordless(part).role(self.part.role());
        if !self.labelled {
            part = part.label(self.label.clone());
        }
        if let Some(checked) = self.part.checked() {
            part = part.checked(checked);
        }
        part = self.says_dropdown(part);
        part = if enabled { part.focusable(self.takes_focus).disabled(false) } else { part.focusable(false).disabled(true) };
        if enabled && self.part.returns() {
            part = part.press_on_return();
        }
        if let (true, true, Some(press)) = (attach.press, enabled, self.press()) {
            part = part.on_press(press);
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
        part = self.put_back_by_keys(self.track(self.added(part), attach));
        // Rune draws its default ring on a control none of whose parts sets a ring or turns it
        // off; this part turns it off, and a ring the style set on the control still draws.
        part = part.child(el().absolute(0.0, 0.0).size(0.0, 0.0).no_focus_ring());
        // What tests look for to press every wired control, and [`super::heard`] for what to keep.
        let part = part.test_id(WIRED);
        // A dim control's press that says why goes on an element around it: the part, off,
        // takes none.
        let why = self.when_disabled.clone().filter(|_| attach.press && self.disabled);
        match (attach.key, why) {
            (true, why) => {
                let keyed = el().key(self.key.clone()).child(part);
                match why {
                    Some(why) => keyed.on_press(why),
                    None => keyed,
                }
            }
            (false, Some(why)) => el().child(part).on_press(why),
            (false, None) => part,
        }
    }

    /// The handlers that keep the flags: each one changes them and so draws the control again.
    fn track(&self, part: El, attach: Attach) -> El {
        let part = self.track_pointer(part.chain_on_focus_change_handler(self.heard_focus()), attach);
        if attach.pressed && !self.disabled { self.track_keys(part) } else { part }
    }

    /// Escape on a `part` that asks takes the question back, and does nothing else.
    fn put_back_by_keys(&self, part: El) -> El {
        let Some(question) = self.question.clone() else { return part };
        part.chain_on_key_preview_handler(KeyHandler::any(move |ev, tx| {
            // Held on, it's the same press still.
            ev.key == Key::Escape && (question.put_back() || tx.key_repeat())
        }))
    }

    /// What keeps [`Flags::focused`], and takes back what the button asks as the focus leaves it.
    fn heard_focus(&self) -> BoolHandler {
        let focus = self.tracked.clone();
        let question = self.question.clone();
        BoolHandler::any(move |focused, tx| {
            if let Some(question) = question.as_ref().filter(|_| !focused) {
                question.put_back();
            }
            let mut t = focus.borrow_mut();
            t.flags.focused = focused && tx.focus_visible();
            // A key held as the focus leaves never comes up here.
            t.key &= focused;
        })
    }

    /// [`Self::track`] on a `group` whose options take the focus, but for the pointer's part: the focus
    /// inside it is the control's, whichever option has it.
    pub(super) fn track_group(&self, group: El, attach: Attach) -> El {
        let group = group.chain_on_focus_within_change_handler(self.heard_focus());
        if attach.pressed && !self.disabled { self.track_keys(group) } else { group }
    }

    /// An `option` of a group the focus comes to shows it when the keyboard moved it there, though the
    /// pointer had put it in the group. Not by the press key: that flips it, and a switch shows no focus for it.
    pub(super) fn track_arrival(&self, option: El) -> El {
        let tracked = self.tracked.clone();
        option.chain_on_focus_change_handler(BoolHandler::any(move |focused, tx| {
            let mut t = tracked.borrow_mut();
            t.flags.focused |= focused && tx.focus_visible() && !t.key;
        }))
    }

    /// `press`, run only for the key that presses the control ([`presses`]) as it goes down.
    pub(super) fn by_key(&self, press: TxHandler) -> TxHandler {
        let tracked = self.tracked.clone();
        TxHandler::from_erased(move |state, tx| {
            let key = tracked.borrow().key;
            if key {
                press.call(state, tx);
            }
        })
    }

    /// Those of [`Flags::hovered`], and of [`Flags::pressed`] by the pointer.
    pub(super) fn track_pointer(&self, mut part: El, attach: Attach) -> El {
        // Over the part, or over what reaches past it: Rune hovers an element while the pointer
        // is over it or over a descendant that takes the pointer.
        let (hover, locals) = (self.tracked.clone(), self.locals.clone());
        part = part.chain_on_hover_change_handler(BoolHandler::any(move |inside, tx| {
            let mut t = hover.borrow_mut();
            t.over = inside;
            t.flags.hovered = attach.hover && inside;
            // Pressed only while the pointer is over it; back over it, still held, again.
            t.flags.pressed = attach.pressed && inside && t.held && tx.pressing();
            locals.hovers(tx);
        }));
        if (attach.pressed || self.question.is_some()) && !self.disabled {
            let (down, question) = (self.tracked.clone(), self.question.clone());
            // Rune tells every observer of every press, wherever it lands.
            part = part.on_any_press_handler(AnyPressHandler::any(move |button, p, _| {
                let mut t = down.borrow_mut();
                let inside = button == PointerButton::Primary && (t.over || within(p));
                if let Some(question) = question.as_ref().filter(|_| !inside) {
                    question.put_back();
                }
                t.held = inside;
                t.flags.pressed = attach.pressed && inside;
            }));
        }
        part
    }

    /// Those of [`Flags::pressed`] by a key, which shows as a pointer press does: down while the key
    /// is. Rune presses on the key going down, after these see it; they never take the key.
    fn track_keys(&self, part: El) -> El {
        // A preview, as `on_key` would make the part a Tab stop and focus it on a click.
        let default = self.returns();
        let key_down = self.tracked.clone();
        let part = part.chain_on_key_preview_handler(KeyHandler::any(move |ev, tx| {
            if presses(ev, default) && !tx.key_repeat() {
                key_down.borrow_mut().key = true;
            }
            false
        }));
        let key_up = self.tracked.clone();
        // Taken only when it lets the control go, so the control is drawn again.
        part.chain_on_key_up_handler(KeyHandler::any(move |ev, _| presses(ev, default) && std::mem::take(&mut key_up.borrow_mut().key)))
    }
}

impl ButtonWiring {
    /// The press, for a kit component that has a handler of its own for it (a button's
    /// `on_press`): `Button::new(label).on_press(wiring.on_press())`.
    /// `S` is the window's state, as the control's builder was written for. Off, or a control with
    /// no press, it does nothing: the kit takes no press either. The control is the kit's from
    /// here on: it can't be attached, and it has one press.
    pub fn on_press<S: 'static>(&self) -> impl Fn(&mut S, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.part.out.replace(true), "control {}: its press is handed out once", self.key);
        let press = self.part.kit.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        let (question, key) = (self.question.clone(), self.key.clone());
        move |state, tx| {
            if let Some(press) = &press {
                #[cfg(feature = "harness")]
                PRESSED.with(|p| p.borrow_mut().push(key.clone()));
                if question.as_ref().is_none_or(|q| q.answered(&key, tx)) {
                    press(state, tx);
                }
            }
        }
    }
}

impl ToggleWiring {
    /// On: Phantom's value, as it is now.
    pub fn checked(&self) -> bool {
        self.part.checked
    }

    /// What sets the value, for a kit component that has a handler of its own for it, carrying
    /// the new value: `Switch::new(on).on_toggle_tx(move |s, tx| set(s, !on, tx))` with
    /// `let set = wiring.on_toggle()`. A value it already has changes nothing. `S`, off, and taking
    /// the control from Phantom as [`ButtonWiring::on_press`].
    pub fn on_toggle<S: 'static>(&self) -> impl Fn(&mut S, bool, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.part.out.replace(true), "control {}: its toggle is handed out once", self.key);
        let flip = self.part.kit.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        let checked = self.part.checked;
        #[cfg(feature = "harness")]
        let key = self.key.clone();
        move |state, on, tx| {
            if let Some(flip) = flip.as_ref().filter(|_| on != checked) {
                #[cfg(feature = "harness")]
                PRESSED.with(|p| p.borrow_mut().push(key.clone()));
                flip(state, tx);
            }
        }
    }
}

impl FieldWiring {
    /// The text, as Phantom holds it now.
    pub fn value(&self) -> &str {
        &self.part.value
    }

    /// What changes the text, for a kit component that has a handler of its own for it, carrying
    /// the new text: Phantom puts it in its state, the caret at its end, and runs the field's own
    /// change. `S`, off, and taking the control from Phantom as [`ButtonWiring::on_press`].
    pub fn on_change<S: 'static>(&self) -> impl Fn(&mut S, String, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.part.change_out.replace(true), "control {}: its change is handed out once", self.key);
        let edit = self.part.edit.as_ref().filter(|_| !self.disabled).map(|e| {
            e.downcast_ref::<Edit<S>>()
                .unwrap_or_else(|| {
                    panic!("the kit component's state is {}, not the one the field was written for", std::any::type_name::<S>())
                })
                .clone()
        });
        let change = self.part.change.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        move |state, text, tx| {
            let Some(edit) = &edit else { return };
            let e = edit(state);
            (e.anchor, e.focus) = (text.len(), text.len());
            e.text = text;
            if let Some(change) = &change {
                change(state, tx);
            }
        }
    }

    /// What Return in the field does, for a kit component's own submit. As [`Self::on_change`].
    pub fn on_submit<S: 'static>(&self) -> impl Fn(&mut S, &mut Tx) + 'static {
        self.claim(Claim::Kit);
        assert!(!self.part.submit_out.replace(true), "control {}: its submit is handed out once", self.key);
        let submit = self.part.submit.as_ref().filter(|_| !self.disabled).map(lift::<S>);
        move |state, tx| {
            if let Some(submit) = &submit {
                submit(state, tx);
            }
        }
    }
}
